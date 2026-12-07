//! Profile pictures for some of the demo's people, kept in the media cache
//! as the engine keeps an avatar it fetched (`postrinch-social`,
//! `media/avatar.rs`): as the user's `@handle` at their provider, fetched
//! now, so the window shows them without reaching any provider for a day.
//! The others have none, and show their letter.
//!
//! Each picture is made here, not a photo: a head and shoulders on a
//! gradient, in that person's colours.

use std::io::Cursor;

use image::{ImageFormat, Rgb, RgbImage};
use postrinch_store::{SocialMedia, Store};

use crate::DemoResult;
use crate::social::{ADA, MIRA, SAM, TOMAS};

/// The side of each picture, in pixels.
const SIDE: u32 = 256;

/// Someone with a picture: their actor, the gradient's two colours and
/// the figure's.
struct Person {
    actor: &'static str,
    top: [u8; 3],
    bottom: [u8; 3],
    figure: [u8; 3],
}

const PEOPLE: [Person; 3] = [
    Person {
        actor: MIRA,
        top: [0xf2, 0x9e, 0x6b],
        bottom: [0xb8, 0x3b, 0x5e],
        figure: [0x3a, 0x1f, 0x2e],
    },
    Person {
        actor: ADA,
        top: [0x7f, 0xc8, 0xd8],
        bottom: [0x2c, 0x5f, 0x9e],
        figure: [0x1c, 0x2a, 0x40],
    },
    Person {
        actor: TOMAS,
        top: [0xc5, 0xe3, 0x8a],
        bottom: [0x3f, 0x8f, 0x5a],
        figure: [0x1f, 0x33, 0x24],
    },
];

/// Keep each picture as `SAM` fetched it at `now_ms`.
pub fn put(store: &Store, now_ms: i64) -> DemoResult<()> {
    for person in &PEOPLE {
        let (handle, domain) = person.actor.split_once('@').expect("an actor");
        let media = SocialMedia {
            account: SAM.into(),
            provider: domain.into(),
            id: format!("@{handle}"),
            url: format!("https://{domain}/api/media/avatar-{handle}"),
            blob: None,
            fetched: Some(now_ms),
            used: None,
            mime: Some("image/png".into()),
            size: None,
            width: Some(SIDE),
            height: Some(SIDE),
            duration_ms: None,
            poster: None,
        };
        store.keep_social_media(&media, &picture(person)?, u64::MAX)?;
    }
    Ok(())
}

/// `person`'s head and shoulders on their gradient, as PNG.
fn picture(person: &Person) -> DemoResult<Vec<u8>> {
    let Person {
        top,
        bottom,
        figure,
        ..
    } = *person;
    let side = SIDE as f32;
    let image = RgbImage::from_fn(SIDE, SIDE, |x, y| {
        let (x, y) = (x as f32 / side, y as f32 / side);
        let head = (x - 0.5).powi(2) + (y - 0.4).powi(2) < 0.17f32.powi(2);
        let shoulders = y > 0.62 && ((x - 0.5) / 0.36).powi(2) + ((y - 1.02) / 0.4).powi(2) < 1.0;
        if head || shoulders {
            return Rgb(figure);
        }
        let mix = |a: u8, b: u8| (f32::from(a) * (1.0 - y) + f32::from(b) * y) as u8;
        Rgb([0, 1, 2].map(|i| mix(top[i], bottom[i])))
    });
    let mut png = Vec::new();
    image.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
    Ok(png)
}
