//! What the window's call reaches outside it, behind one seam: asking the
//! host to join a place's call, and the joined call's media and line.
//!
//! The real ones are the engine (`Social::join_call`, and
//! `Social::rejoin_call` once one's line to a call was lost) and
//! [`CallMedia`] with its [`CallHandle`]; a test hands `call_join` fakes
//! through [`crate::call_ui::Reach`] and sees what joining, leaving and
//! acting do with no provider or device behind them.

use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::time::Duration;

use postrinch_calls::{CallMedia, CallView, Camera, DeviceProblem, Microphone, Screen};
use postrinch_ofscp::ofscp_core::wire::CallScope;
use postrinch_social::{CallEvents, CallHandle, JoinOptions, SocialError};
use postrinch_store::PlaceRef;

/// A joined call's media and line, as the window uses them.
pub(crate) trait InCall {
    /// The call as it stands.
    fn view(&self) -> CallView;
    /// Call `changed` whenever the view changes.
    fn on_change(&self, changed: Box<dyn FnMut()>);
    /// Mute or unmute, as one asks: with no microphone open the host is
    /// still told muted, until one opens.
    fn set_muted(&self, muted: bool);
    fn set_deafened(&self, deafened: bool);
    /// Turn the camera on with `camera`, or off with `None`.
    fn set_camera(&self, camera: Option<Camera>);
    /// Share `screen`, or stop sharing with `None`.
    fn set_screen(&self, screen: Option<Screen>);
    /// Open microphone `id` (`None`: the system default) and be heard
    /// through it once open, as muted or not as one is then; only the
    /// microphone asked for last is used (`CallMedia::use_microphone`).
    /// The view shows it opening meanwhile.
    fn use_microphone(&self, id: Option<String>) -> Opening;
    /// Clear the view's notices, once shown.
    fn dismiss(&self);
    /// Leave the call: the media stops now, and the host is told at once.
    /// What it gives is done when the host heard, or after two seconds.
    fn leave(&self) -> Left;
    /// When the call started, for its clock.
    fn started_at(&self) -> jiff::Timestamp;
    /// The id of the call channel it is in now, which a moderator's move
    /// changes (§9.6); `None` for a private conversation's call.
    fn channel(&self) -> Option<String>;
    /// Tell the host one leaves, waiting at most `wait` for it to hear:
    /// the app is quitting, and nothing runs after.
    fn leave_before_quitting(&self, wait: Duration);
    /// The call's id at its host, to join that call again and no other.
    fn call_id(&self) -> String;
}

/// A microphone opening for the call: an error only when the one asked
/// for last would not open.
pub(crate) type Opening = Pin<Box<dyn Future<Output = Result<(), DeviceProblem>>>>;

/// A call being left, done once the host heard or it gave up waiting.
pub(crate) type Left = Pin<Box<dyn Future<Output = ()>>>;

/// What a joined call's media starts with.
#[derive(Default)]
pub(crate) struct Bring {
    /// The microphone getting ready opened, if any.
    pub microphone: Option<Microphone>,
    /// Joined deafened, the mute undeafening goes back to: as one was
    /// before deafening, ahead of a call joined again (`CallMedia::start`).
    pub muted_before_deafening: Option<bool>,
}

/// The host took a join: start its media with what it brings. Dropped
/// instead, the participation is let go. Why not, if the call was over
/// meanwhile or the engine went.
pub(crate) type Joined = Box<dyn FnOnce(Bring) -> Result<Rc<dyn InCall>, String>>;

/// A camera opening: what [`crate::call_ui::Reach::camera`] gives.
pub(crate) type CameraOpening = Pin<Box<dyn Future<Output = Result<Camera, DeviceProblem>>>>;

/// The real camera opening: camera `id` (`None`: the system default).
pub(crate) fn open_camera(id: Option<String>) -> CameraOpening {
    Box::pin(async move { Camera::open(id.as_deref()).await })
}

/// A screen share opening: what [`crate::call_ui::Reach::screen`] gives.
pub(crate) type ScreenOpening = Pin<Box<dyn Future<Output = Result<Screen, DeviceProblem>>>>;

/// The real screen share opening: the system's own picker.
pub(crate) fn open_screen() -> ScreenOpening {
    Box::pin(Screen::open())
}

/// What hears the host's answer to a join, on the window's thread.
pub(crate) type Answer = Box<dyn FnOnce(Result<Joined, String>)>;

/// Asks the host to join the call of a place; `false`, with the
/// [`Answer`] never called, when the engine is not running.
pub(crate) type JoinCall = fn(PlaceRef, JoinOptions, Answer) -> bool;

/// Why a call was not joined again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotRejoined {
    /// The call is over, or another one is on in its place now.
    Over,
    /// Anything else, in words: it may well work if tried again.
    Why(String),
}

/// What hears the host's answer to joining a call again.
pub(crate) type Rejoined = Box<dyn FnOnce(Result<Joined, NotRejoined>)>;

/// Asks the host to join the call (by id) of a place again; `false`,
/// with the [`Rejoined`] never called, when the engine is not running.
pub(crate) type RejoinCall = fn(PlaceRef, String, JoinOptions, Rejoined) -> bool;

/// The real join: the engine's, its answer heard on the window's thread
/// whatever view asked.
pub(crate) fn join_at_host(place: PlaceRef, options: JoinOptions, answer: Answer) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let PlaceRef { account, id } = place;
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.join_call(&account, &id, options).await },
        move |answered| {
            let _ = tx.send(answered);
        },
    );
    if !asked {
        return false;
    }
    crate::call_join::detached(async move {
        let answered = match rx.await {
            Ok(answered) => crate::social_join::flat(answered),
            Err(_) => Err(crate::social_said::STOPPED.to_owned()),
        };
        answer(answered.map(|(handle, events)| -> Joined {
            Box::new(move |bring| start(handle, events, bring))
        }));
    });
    true
}

/// The real join again: the engine's, which joins only the call `call`
/// and never starts or rings one.
pub(crate) fn rejoin_at_host(
    place: PlaceRef,
    call: String,
    options: JoinOptions,
    answer: Rejoined,
) -> bool {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let PlaceRef { account, id } = place;
    let asked = crate::social_accounts::on_engine(
        move |social| async move { social.rejoin_call(&account, &id, &call, options).await },
        move |answered| {
            let _ = tx.send(answered);
        },
    );
    if !asked {
        return false;
    }
    crate::call_join::detached(async move {
        let answered = match rx.await {
            Ok(Ok(Ok(joined))) => Ok(joined),
            Ok(Ok(Err(SocialError::CallOver))) => Err(NotRejoined::Over),
            Ok(Ok(Err(e))) => Err(NotRejoined::Why(crate::social_join::trouble(&e))),
            Ok(Err(why)) => Err(NotRejoined::Why(why)),
            Err(_) => Err(NotRejoined::Why(crate::social_said::STOPPED.to_owned())),
        };
        answer(answered.map(|(handle, events)| -> Joined {
            Box::new(move |bring| start(handle, events, bring))
        }));
    });
    true
}

/// Start the media of the call `handle` joined.
fn start(handle: CallHandle, events: CallEvents, bring: Bring) -> Result<Rc<dyn InCall>, String> {
    let Some(engine) = crate::actions::engine() else {
        return Err(crate::social_said::STOPPED.to_owned());
    };
    let Bring {
        microphone,
        muted_before_deafening,
    } = bring;
    let runtime = &engine.runtime;
    let media = CallMedia::start(
        handle.clone(),
        events,
        runtime,
        microphone,
        None,
        muted_before_deafening,
    )
    .ok_or_else(|| "the call was over before it was joined.".to_owned())?;
    Ok(Rc::new(Real {
        media,
        handle,
        runtime: engine.runtime,
    }))
}

/// A call's real media and line.
struct Real {
    media: CallMedia,
    handle: CallHandle,
    /// Sync's runtime, where the handle's socket lives.
    runtime: tokio::runtime::Handle,
}

impl InCall for Real {
    fn view(&self) -> CallView {
        self.media.view()
    }

    fn on_change(&self, changed: Box<dyn FnMut()>) {
        self.media.on_change(changed);
    }

    fn set_muted(&self, muted: bool) {
        self.media.set_muted(muted);
    }

    fn set_deafened(&self, deafened: bool) {
        self.media.set_deafened(deafened);
    }

    fn set_camera(&self, camera: Option<Camera>) {
        self.media.set_camera(camera);
    }

    fn set_screen(&self, screen: Option<Screen>) {
        self.media.set_screen(screen);
    }

    fn use_microphone(&self, id: Option<String>) -> Opening {
        Box::pin(self.media.open_microphone(id))
    }

    fn dismiss(&self) {
        self.media.dismiss();
    }

    fn leave(&self) -> Left {
        let leaving = self.media.leave();
        Box::pin(async move {
            if !leaving.heard().await {
                tracing::info!("the host did not hear the call left");
            }
        })
    }

    fn started_at(&self) -> jiff::Timestamp {
        self.handle.call().started_at
    }

    fn channel(&self) -> Option<String> {
        match self.handle.call().scope {
            CallScope::Channel { channel_id, .. } => Some(channel_id.as_str().to_owned()),
            _ => None,
        }
    }

    fn leave_before_quitting(&self, wait: Duration) {
        let handle = self.handle.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.runtime.spawn(async move {
            let _ = tx.send(handle.leave().await);
        });
        match rx.recv_timeout(wait) {
            Ok(Ok(())) => tracing::info!("left the call before quitting"),
            Ok(Err(e)) => tracing::info!("the call was not left before quitting: {e}"),
            Err(_) => tracing::info!("the host did not hear the call left in {wait:?}"),
        }
    }

    fn call_id(&self) -> String {
        self.handle.call().id.as_str().to_owned()
    }
}
