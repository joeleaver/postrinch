//! The two halves a caller holds: [`Connection`] to send on, [`Events`]
//! to read from.

use ofscp_core::ws::{
    Command, Empty, Envelope, Event, Subscribe, Subscribed, Unsubscribe, Unsubscribed,
};
use ofscp_core::{Actor, Authority, LocalId};
use tokio::sync::{mpsc, oneshot, watch};

use super::driver::Ids;
use super::{CloseReason, Incoming, RequestError};

/// What the driver is asked to do.
pub(super) enum Op {
    /// Send a command, as frame `id` when the caller took one; with
    /// `reply`, wait for the frame that answers it.
    Send {
        id: Option<String>,
        command: Box<Command>,
        reply: Option<oneshot::Sender<Result<Envelope<Event>, RequestError>>>,
    },
    /// Close the connection.
    Close,
}

/// Sends on a signed-in connection. Cheap to clone; the connection closes
/// when the last clone is dropped, or on [`Connection::close`].
#[derive(Debug, Clone)]
pub struct Connection {
    pub(super) ops: mpsc::Sender<Op>,
    pub(super) ids: Ids,
    pub(super) authority: Authority,
    pub(super) actor: Actor,
    pub(super) closed: watch::Receiver<Option<CloseReason>>,
    pub(super) serial: u64,
}

/// Reads a connection's events, in the order the provider sent them, up
/// to [`Incoming::Closed`].
#[derive(Debug)]
pub struct Events {
    pub(super) rx: mpsc::Receiver<Incoming>,
}

impl Events {
    /// The next event; `None` after [`Incoming::Closed`].
    pub async fn recv(&mut self) -> Option<Incoming> {
        self.rx.recv().await
    }
}

impl Connection {
    /// Which connection this is: the same for every clone, and for no
    /// other connection opened in this run. Frame ids ([`super::frame_order`])
    /// count per connection, so an order is only compared with another of
    /// the same connection.
    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// The provider.
    pub fn authority(&self) -> &Authority {
        &self.authority
    }

    /// Who is signed in.
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// How the connection ended, once it has.
    pub fn close_reason(&self) -> Option<CloseReason> {
        self.closed.borrow().clone()
    }

    fn gone(&self) -> RequestError {
        RequestError::Closed(
            self.close_reason()
                .unwrap_or_else(|| CloseReason::Dropped("the connection's task ended".into())),
        )
    }

    /// Send `command` and wait for the frame whose `correlationId` is its
    /// id: an acknowledgement, the event it caused (such as the
    /// `message.created` for a `message.create`), or an `error`, which
    /// comes back as [`RequestError::Rejected`]. An event that is also a
    /// timeline change is delivered to [`Events`] too, and so is
    /// `subscribed`, which says where what was subscribed begins there.
    pub async fn request(&self, command: Command) -> Result<Envelope<Event>, RequestError> {
        let (tx, rx) = oneshot::channel();
        self.ops
            .send(Op::Send {
                id: None,
                command: Box::new(command),
                reply: Some(tx),
            })
            .await
            .map_err(|_| self.gone())?;
        rx.await.map_err(|_| self.gone())?
    }

    /// Send `command` without waiting for anything, for commands no reply
    /// answers (`typing.start`, `typing.stop`, `presence.set`).
    pub async fn send(&self, command: Command) -> Result<(), RequestError> {
        self.send_op(None, command).await
    }

    /// A frame id no other frame of this connection has (§7.1), for
    /// [`Connection::send_as`]: taken before sending, so a caller can be
    /// ready for what answers the frame before it goes.
    pub fn next_id(&self) -> String {
        self.ids.next()
    }

    /// Send `command` as frame `id`, from [`Connection::next_id`], without
    /// waiting for anything. For a command that is answered only when it
    /// is refused (`call.signal`, §9.4): the refusal arrives among the
    /// [`Events`] with `id` as its `correlationId`.
    pub async fn send_as(&self, id: String, command: Command) -> Result<(), RequestError> {
        self.send_op(Some(id), command).await
    }

    async fn send_op(&self, id: Option<String>, command: Command) -> Result<(), RequestError> {
        self.ops
            .send(Op::Send {
                id,
                command: Box::new(command),
                reply: None,
            })
            .await
            .map_err(|_| self.gone())
    }

    /// Subscribe to channels, from their last cursors when resuming (§7.1).
    /// The answer's `truncated` lists the channels whose gap the provider
    /// would not replay: backfill those over REST (§7.2).
    pub async fn subscribe(&self, subscribe: Subscribe) -> Result<Subscribed, RequestError> {
        match self.request(Command::Subscribe(subscribe)).await?.body {
            Event::Subscribed(ack) => Ok(ack),
            other => Err(RequestError::Unexpected(other.kind().to_owned())),
        }
    }

    /// Stop receiving channels' events.
    pub async fn unsubscribe(&self, channels: Vec<LocalId>) -> Result<Unsubscribed, RequestError> {
        match self
            .request(Command::Unsubscribe(Unsubscribe { channels }))
            .await?
            .body
        {
            Event::Unsubscribed(ack) => Ok(ack),
            other => Err(RequestError::Unexpected(other.kind().to_owned())),
        }
    }

    /// Ping the provider and wait for its `pong` (§7.1).
    pub async fn ping(&self) -> Result<(), RequestError> {
        match self.request(Command::Ping(Empty {})).await?.body {
            Event::Pong(_) => Ok(()),
            other => Err(RequestError::Unexpected(other.kind().to_owned())),
        }
    }

    /// Close the connection. [`Events`] ends with
    /// [`CloseReason::Client`].
    pub async fn close(&self) {
        // The driver may have ended already; then it is closed anyway.
        let _ = self.ops.send(Op::Close).await;
    }
}
