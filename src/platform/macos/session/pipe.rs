//! Length-prefixed messages on private anonymous pipes. Only the two copies
//! of this executable communicate. No images, recognized text or file paths.
use super::{Keys, Region};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, Read, Write};

const MAX_MESSAGE: usize = 4096;

#[derive(Serialize, Deserialize, Debug)]
pub(crate) enum Request {
    Menu(i32),
    Region(Region),
    Keys(Box<Keys>),
    History(bool),
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub(crate) enum Reply {
    Idle(u64),
    Pins { count: u32, hidden: bool },
    Settings,
    Retry,
    Quit,
    Busy,
}

pub(super) fn send(mut writer: impl Write, message: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(message)?;
    if data.len() > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    writer.write_all(&(data.len() as u16).to_le_bytes())?;
    writer.write_all(&data)?;
    writer.flush()
}

pub(super) fn read<T: DeserializeOwned>(mut reader: impl Read) -> io::Result<T> {
    let mut size = [0; 2];
    reader.read_exact(&mut size)?;
    let len = u16::from_le_bytes(size) as usize;
    if !(1..=MAX_MESSAGE).contains(&len) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    reader.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_frames_in_the_expected_direction_are_accepted() {
        let mut data = Vec::new();
        send(&mut data, &Reply::Idle(4)).unwrap();
        let split = data.len();
        assert!(read::<Request>(data.as_slice()).is_err());
        assert!(read::<Reply>(&data[..split - 1]).is_err());
        assert!(read::<Reply>(&[255, 255][..]).is_err());
        assert!(read::<Reply>(&[0, 0][..]).is_err());
        send(&mut data, &Reply::Settings).unwrap();
        let mut stream = data.as_slice();
        assert_eq!(read::<Reply>(&mut stream).unwrap(), Reply::Idle(4));
        assert_eq!(read::<Reply>(&mut stream).unwrap(), Reply::Settings);
        assert!(stream.is_empty());
    }

    #[test]
    fn negative_display_origin_and_fractional_selection_round_trip() {
        let region = Region {
            display: 42,
            screen: [-1920., -80., 1920., 1080.],
            crop: [0.5, 20.25, 403., 100.5],
        };
        let mut bytes = Vec::new();
        send(&mut bytes, &Request::Region(region)).unwrap();
        let Request::Region(received) = read(bytes.as_slice()).unwrap() else {
            panic!()
        };
        assert_eq!(region, received);
    }
}
