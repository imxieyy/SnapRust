//! Run encoding and disk I/O off the UI thread, then route the result
//! back to the editor that requested it.
use crate::events::{self, EditorReply, SessionId};
pub use snaprust_core::output::{Destination, Export};
use snaprust_core::{Picture, output::encode};

pub fn start(session: SessionId, image: Picture, destination: Destination) {
    std::thread::spawn(move || {
        let result = encode(&image, destination);
        events::reply(session, EditorReply::Exported { image, result });
    });
}
