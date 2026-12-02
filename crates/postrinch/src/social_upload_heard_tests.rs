use std::path::PathBuf;

use super::*;
use crate::social_compose::TrayKind;

fn tray_item(name: &str) -> TrayItem {
    TrayItem {
        n: 0,
        media: file(name),
        name: name.into(),
        size: None,
        kind: TrayKind::File,
        thumb: None,
        hold: None,
    }
}

fn file(name: &str) -> DraftMedia {
    DraftMedia::File {
        path: PathBuf::from(format!("/tmp/{name}")),
        mime: None,
    }
}

fn upload(name: &str, state: DraftUploadState) -> DraftFileUpload {
    DraftFileUpload {
        account: "sam@forumall.example".into(),
        draft: "d1".into(),
        media: file(name),
        state,
    }
}

fn going(sent: u64, total: u64) -> DraftUploadState {
    DraftUploadState::Uploading { sent, total }
}

fn up() -> DraftUploadState {
    DraftUploadState::Uploaded { at: 1 }
}

fn failed(error: &str) -> DraftUploadState {
    DraftUploadState::Failed {
        error: error.into(),
        refused: false,
    }
}

#[test]
fn the_foot_counts_the_file_going_up_among_the_tray_s() {
    let tray: Vec<TrayItem> = ["a.png", "b.png", "c.mp4"]
        .iter()
        .map(|n| tray_item(n))
        .collect();
    let mut heard = vec![
        upload("a.png", up()),
        upload("b.png", going(31, 50)),
        upload("c.mp4", going(0, 0)),
    ];
    assert_eq!(uploading(&heard, "d1", &tray), Some((2, 3)));
    assert_eq!(
        tile_upload(&heard, "d1", &file("b.png")),
        TileUpload::Going(62)
    );
    assert_eq!(
        tile_upload(&heard, "d1", &file("c.mp4")),
        TileUpload::Going(0)
    );
    assert_eq!(uploading(&heard, "another", &tray), None);
    hear(&mut heard, upload("b.png", up()));
    hear(&mut heard, upload("c.mp4", failed("too large")));
    assert_eq!(uploading(&heard, "d1", &tray), None);
    assert_eq!(
        tile_upload(&heard, "d1", &file("c.mp4")),
        TileUpload::Failed("too large".into())
    );
}

#[test]
fn late_progress_does_not_take_back_that_a_file_is_up() {
    let mut heard = vec![upload("a.png", up())];
    hear(&mut heard, upload("a.png", going(5, 10)));
    assert_eq!(heard, [upload("a.png", up())]);
}

#[test]
fn what_is_told_of_a_file_taken_out_is_not_kept() {
    let mut heard = Vec::new();
    hear(&mut heard, upload("a.png", going(5, 10)));
    assert!(heard.is_empty());
}
