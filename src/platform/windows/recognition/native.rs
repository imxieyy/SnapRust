//! WinRT OCR and optional face detection operate on local Gray8 pixels.
//! All WinRT objects live on a worker until the last result has been read.
use super::{Answer, FAILED, Recognition, RecognitionKind, Rect, privacy};
use image::{GrayImage, imageops};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::{FaceAnalysis::FaceDetector, Ocr::OcrEngine},
    Storage::Streams::DataWriter,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::RuntimeType,
};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: Created only after successful initialization on this worker.
        unsafe { RoUninitialize() };
    }
}

struct Failure(&'static str);
impl From<windows::core::Error> for Failure {
    fn from(_: windows::core::Error) -> Self {
        Self(FAILED)
    }
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>, deadline: Instant) -> Result<T, Failure> {
    let (done, ready) = mpsc::channel();
    // WinRT owns the handler. A late callback retains only the sending end,
    // never the image, editor, or the next request's token.
    op.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
        let _ = done.send(());
        Ok(())
    }))?;
    if ready
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .is_err()
    {
        let _ = op.Cancel();
        return Err(Failure("本地识别超时，请缩小选区后重试。"));
    }
    Ok(op.GetResults()?)
}

fn engine() -> Result<OcrEngine, Failure> {
    let languages = OcrEngine::AvailableRecognizerLanguages()?;
    let mut installed = Vec::new();
    for i in 0..languages.Size()? {
        let language = languages.GetAt(i)?;
        let tag = language.LanguageTag()?.to_string().to_ascii_lowercase();
        // Chinese OCR also accepts the Latin characters in mixed lines.
        let priority = if tag.starts_with("zh-hans") || tag == "zh-cn" {
            0
        } else if tag.starts_with("zh") {
            1
        } else if tag.starts_with("en") {
            2
        } else {
            continue;
        };
        installed.push((priority, language));
    }
    installed.sort_by_key(|(priority, _)| *priority);
    installed
        .iter()
        .find_map(|(_, language)| OcrEngine::TryCreateFromLanguage(language).ok())
        .ok_or(Failure(
            "未找到可用的中英文 OCR，请在 Windows 设置的语言选项中安装文字识别组件。",
        ))
}

pub(super) fn recognize(gray: GrayImage, kind: RecognitionKind) -> Answer {
    run(gray, kind).map_err(|error| error.0.to_owned())
}

fn run(gray: GrayImage, kind: RecognitionKind) -> Result<Recognition, Failure> {
    // SAFETY: This synchronous entry point runs on a background thread;
    // the guard outlives all its WinRT objects and balances RoInitialize.
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let _apartment = Apartment;
    let deadline = Instant::now() + Duration::from_secs(15);
    let size = gray.dimensions();
    let limit = OcrEngine::MaxImageDimension()?;
    if size.0.max(size.1) > limit {
        return Err(Failure("选区超过系统 OCR 尺寸上限，请缩小后重试。"));
    }
    let engine = engine()?;
    let bitmap = bitmap(gray, limit)?;
    let result = wait(engine.RecognizeAsync(&bitmap)?, deadline)?;
    let lines = result.Lines()?;
    let mut text = Vec::new();
    let mut boxes = Vec::new();
    for i in 0..lines.Size()? {
        let line = lines.GetAt(i)?;
        if kind == RecognitionKind::Text {
            let content = line.Text()?.to_string();
            if !content.trim().is_empty() {
                text.push(content);
            }
            continue;
        }
        let words = line.Words()?;
        let mut fragments = Vec::new();
        for j in 0..words.Size()? {
            let word = words.GetAt(j)?;
            let bounds = word.BoundingRect()?;
            let Some(rect) = clip([bounds.X, bounds.Y, bounds.Width, bounds.Height], size) else {
                continue;
            };
            if kind == RecognitionKind::Layout {
                // Geometry only. Never request, cache or deliver any text
                // from a layout operation. The editor applies the crop origin.
                boxes.push(rect);
            } else {
                fragments.push((word.Text()?.to_string(), rect));
            }
        }
        if !fragments.is_empty() {
            privacy::add_matches(&fragments, size, &mut boxes);
        }
    }
    match kind {
        RecognitionKind::Layout => Ok(Recognition::Layout(boxes)),
        RecognitionKind::Text if !text.is_empty() => {
            Ok(Recognition::Text(text.join("\n").replace('\0', "�")))
        }
        RecognitionKind::Sensitive => {
            add_faces(&bitmap, deadline, size, &mut boxes)?;
            if boxes.is_empty() {
                return Err(Failure("未发现敏感信息，请检查并手动遮盖遗漏处。"));
            }
            Ok(Recognition::Sensitive(boxes))
        }
        _ => Err(Failure("未识别到文字，请框选更清晰的文字。")),
    }
}

fn bitmap(gray: GrayImage, limit: u32) -> Result<SoftwareBitmap, Failure> {
    let (w, h) = gray.dimensions();
    // A selected text strip can be much smaller than the minimum OCR input.
    // Expand with white at the bottom/right only, keeping coordinates intact.
    let (width, height) = (w.max(64).min(limit), h.max(64).min(limit));
    let pixels = if (w, h) == (width, height) {
        gray
    } else {
        let mut padded = GrayImage::from_pixel(width, height, image::Luma([255]));
        imageops::replace(&mut padded, &gray, 0, 0);
        padded
    };
    let writer = DataWriter::new()?;
    writer.WriteBytes(pixels.as_raw())?;
    drop(pixels);
    Ok(SoftwareBitmap::CreateCopyFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Gray8,
        width as i32,
        height as i32,
    )?)
}

fn add_faces(
    bitmap: &SoftwareBitmap,
    deadline: Instant,
    size: (u32, u32),
    boxes: &mut Vec<Rect>,
) -> Result<(), Failure> {
    if !FaceDetector::IsSupported().unwrap_or(false)
        || !FaceDetector::IsBitmapPixelFormatSupported(BitmapPixelFormat::Gray8).unwrap_or(false)
    {
        return Ok(());
    }
    let detector = wait(FaceDetector::CreateAsync()?, deadline)?;
    let faces = wait(detector.DetectFacesAsync(bitmap)?, deadline)?;
    for i in 0..faces.Size()? {
        let b = faces.GetAt(i)?.FaceBox()?;
        if let Some(rect) = clip(
            [b.X as f32, b.Y as f32, b.Width as f32, b.Height as f32],
            size,
        ) {
            boxes.push(privacy::pad(rect, size, 0.18));
        }
    }
    Ok(())
}

pub(super) fn clip([x, y, w, h]: [f32; 4], (width, height): (u32, u32)) -> Option<Rect> {
    if ![x, y, w, h].into_iter().all(f32::is_finite) || w <= 0. || h <= 0. {
        return None;
    }
    let left = x.floor() as u32;
    let top = y.floor() as u32;
    let right = ((x + w).ceil() as u32).min(width);
    let bottom = ((y + h).ceil() as u32).min(height);
    (right > left && bottom > top).then(|| [left, top, right - left, bottom - top])
}
