use postrinch_social::{DraftFileUpload, UploadProgress};
use postrinch_store::DraftMedia;

use super::*;

fn uploading(client_id: &str, sent: u64) -> LiveEvent {
    LiveEvent::Uploading(UploadProgress {
        account: "Ada@a.example".into(),
        client_id: client_id.into(),
        place: None,
        file: 0,
        files: 1,
        name: "a.png".into(),
        media: file(),
        sent,
        total: 10,
    })
}

fn file() -> DraftMedia {
    DraftMedia::File {
        path: "/tmp/a.png".into(),
        mime: None,
    }
}

#[test]
fn a_file_goes_up_until_it_is_up_or_its_message_ends() {
    let key = |client_id| draft_key("ada@a.example", client_id, &file());
    let mut sending = HashMap::new();
    note_sent(&mut sending, Some(&uploading("c1", 4)));
    note_sent(&mut sending, Some(&uploading("c2", 5)));
    assert_eq!(sending.get(&key("c1")), Some(&(4, 10)));
    note_sent(&mut sending, Some(&uploading("c1", 10)));
    assert_eq!(sending.get(&key("c1")), None);

    note_sent(&mut sending, Some(&uploading("c1", 4)));
    let not_sent = LiveEvent::NotSent {
        account: "ada@a.example".into(),
        client_id: "c1".into(),
        place: None,
        error: "no".into(),
        refused: false,
    };
    note_sent(&mut sending, Some(&not_sent));
    assert_eq!(sending.keys().collect::<Vec<_>>(), [&key("c2")]);
    note_sent(&mut sending, Some(&uploading("c1", 4)));
    let failed = LiveEvent::DraftUpload(DraftFileUpload {
        account: "ada@a.example".into(),
        draft: "c1".into(),
        media: file(),
        state: DraftUploadState::Failed {
            error: "no".into(),
            refused: false,
        },
    });
    note_sent(&mut sending, Some(&failed));
    assert_eq!(sending.keys().collect::<Vec<_>>(), [&key("c2")]);
    note_sent(&mut sending, None);
    assert!(sending.is_empty());
}
