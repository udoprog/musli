/// Define API types.
///
/// Defining an `endpoint` causes a type to be generated which is a marker type
/// for the endpoint, which binds together the request and response types.
///
/// Defining a broadcast simply associates a broadcast with a marker type.
///
/// The marker type is used with the various types used when interacting with an
/// API endpoint or broadcast, such as:
///
/// * [`web::Request`]
/// * [`web::Listener`]
///
/// These are in turn extended with the relevant API using them:
///
/// * [`yew022`] for yew `0.22.x`.
/// * [`yew023`] for yew `0.23.x`.
///
/// <br>
///
/// # Macro usage
///
/// The macro defines a set of endpoints and broadcasts, each of which is
/// represented by an uninhabitable type-level marker declared through a `type`
/// declaration.
///
/// On top of the API types, this macro also generates a `debug_id` function
/// with the following signature:
///
/// ```rust
/// use musli_net_core::api::MessageId;
///
/// fn debug_id(id: MessageId) -> impl core::fmt::Debug {
///     # "fake"
/// }
/// ```
///
/// This method can be used to debug a message id, unknown message ids will be
/// identified with an `Unknown("<id>")` debug printing.
///
/// Each type-level marker will implement either [`api::Endpoint`] or
/// [`api::Broadcast`]. And they will have an associated constant named `ID`
/// which matches the kind that is associated with them.
///
/// These roughly follow the structure of:
///
/// ```text
/// pub type <name>;
///
/// impl Endpoint for <name> {
///     <definition>
/// }
///
/// impl Broadcast for <name> {
///     <definition>
/// }
/// ```
///
/// Implementing an `Endpoint` can define requests and responses. The first
/// response defined is required and is the default response that certain APIs
/// will expect the endpoint to return. Any number of requests can be
/// specified, this allows for different "sender types" to be defined, but
/// their over the wire format has to be the same.
///
/// Types specified as request types have to implement [`musli::Encode`] and
/// types set as response types must implement [`musli::Decode`].
///
/// ```text
/// (#[musli(..)])?
/// pub type Hello;
///
/// impl Endpoint for Hello (where <bounds>)? {
///     impl<'de> Request for HelloRequest<'de> (where <bounds>)?;
///     type Response<'de> = HelloResponse<'de>;
/// }
/// ```
///
/// Implementing a `Broadcast` can define events, which are messages sent from
/// the server to the client. At least one event type is required. Any number of
/// events can be specified which allows for different "sender types" to be
/// defined, but their over the wire format has to be the same.
///
/// The primary decoded event type can be declared explicitly with
/// `type Event<'de> = ...;`. If omitted, the first non-generic `impl Event`
/// (with at most one lifetime parameter) is used as the primary event.
///
/// ```text
/// (#[musli(..)])?
/// pub type Tick;
///
/// impl Broadcast for Tick (where <bounds>)? {
///     impl(<'lt>)? Event for OwnedTickEvent (where <bounds>)?;
///     type Event<'de> = TickEvent<'de>;
/// }
/// ```
///
/// <br>
///
/// # Attributes
///
/// ## List-level inner attributes
///
/// Inner attributes may appear at the top of `define!` before any items:
///
/// * `#![musli(namespace = "<ns>")]` - Prefixes every default message id in the
///   list with `<ns>.`, such as `"auth.Login"`. Useful for libraries meant to
///   be included on a shared connection without risking name clashes.
/// * `#![musli(vis = <vis>)]` - Sets the visibility of the generated `Request`
///   and `Event` enums and `debug_id` function (for example `pub(crate)` or
///   empty for private). When omitted, visibility is derived from the declared
///   `type` items (or `pub` when no `type` items are declared).
/// * `#![musli(crate = <path>)]` - Overrides the path used to resolve
///   `musli-net-core` support items.
///
/// ## Item attributes
///
/// * `#[musli(id = "<id>")]` - Explicitly sets the wire [`MessageId`] of an
///   endpoint or broadcast (1 to 31 bytes of `a-z`, `A-Z`, `0-9`, `.`, `_`,
///   `-`, `/` and `:`; cannot start with `$`). Overrides both the type name and
///   any list-level `namespace`. Without it, the default id is `<TypeName>` (or
///   `<namespace>.<TypeName>`), which must fit within 31 bytes.
///
/// ```text
/// #[musli(id = "tick")]
/// pub type Tick;
///
/// impl Broadcast for Tick {
///     impl Event for OwnedTickEvent;
///     impl<'de> Event for TickEvent<'de>;
///     type Event<'de> = TickEvent<'de>;
/// }
/// ```
///
/// <br>
///
/// # Helper enums
///
/// Each type declared within the macro becomes a variant inside of helper enums
/// that implement the [`api::Id`] trait.
///
/// If a type implements `Endpoint`, it becomes part of the `Request` enum. If
/// it implements `Broadcast` it becomes part of the `Event` enum.
///
///
/// ```
/// use musli::{Decode, Encode};
/// use musli_net_core::api::{self, Id};
///
/// #[derive(Encode, Decode)]
/// pub struct HelloRequest<'de> {
///     pub message: &'de str,
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct HelloResponse<'de> {
///     pub message: &'de str,
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct TickEvent<'de> {
///     pub message: &'de str,
///     pub tick: u32,
/// }
///
/// api::define! {
///     pub type Hello;
///
///     impl Endpoint for Hello {
///         impl<'de> Request for HelloRequest<'de>;
///         type Response<'de> = HelloResponse<'de>;
///     }
///
///     pub type Tick;
///
///     impl Broadcast for Tick {
///         impl<'de> Event for TickEvent<'de>;
///     }
/// }
///
/// fn main() {
///     let request = Request::from_id(Hello::ID);
///     assert_eq!(request, Request::Hello);
///
///     // Tick is not a request, so it becomes an unknown Request id.
///     let request = Request::from_id(Tick::ID);
///     assert_eq!(request, Request::Unknown(Tick::ID));
///
///     let event = Event::from_id(Tick::ID);
///     assert_eq!(event, Event::Tick);
///
///     // Hello is not a broadcast, so it becomes an unknown Event id.
///     let event = Event::from_id(Hello::ID);
///     assert_eq!(event, Event::Unknown(Hello::ID));
/// }
/// ```
///
/// <br>
///
/// # Including other lists
///
/// A list can include the list of another `define!` invocation, such as one
/// shipped by a library, so that the two can be carried on the same
/// connection:
///
/// ```text
/// include <path> as <Name>;
/// ```
///
/// `<path>` is the module the other `define!` was invoked in, and `<Name>`
/// names the variant it is included as in the `Request` and `Event` enums,
/// which wraps the `Request` and `Event` enums of the included list. The
/// marker types of the included list keep their ids and are used as they
/// are, by the client and the server alike. The variants are documented by
/// any doc comments on the `include`.
///
/// Every id of every list on a connection must be unique, since it is all
/// the client and the server use to tell messages apart. This is checked at
/// compile time: an id of the list which is also used by a list it includes,
/// or an id shared by two included lists, fails the build. A library list
/// which is meant to be included should set `#![musli(namespace = "...")]` so
/// its default ids never clash with an application's own names.
///
/// On the server, the composed `Request` enum is used as the [`ws::Handler::Id`]
/// as usual, and the requests of the included list are routed by matching on
/// its variant, such as by passing them on to a handler shipped with the
/// included list. A handler for the included list can instead be combined
/// with one for an application's own list (which does not include it) with
/// [`ws::Handler::or`].
///
/// ```
/// use musli::{Decode, Encode};
/// use musli_net_core::api::{self, Id};
///
/// /// A list shipped by a library.
/// mod auth {
///     use musli::{Decode, Encode};
///     use musli_net_core::api;
///
///     #[derive(Encode, Decode)]
///     pub struct LoginRequest;
///
///     #[derive(Encode, Decode)]
///     pub struct SessionEvent;
///
///     api::define! {
///         #![musli(namespace = "auth")]
///
///         pub type Login;
///
///         impl Endpoint for Login {
///             impl Request for LoginRequest;
///             type Response<'de> = bool;
///         }
///
///         pub type Session;
///
///         impl Broadcast for Session {
///             impl Event for SessionEvent;
///         }
///     }
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct HelloRequest;
///
/// api::define! {
///     pub type Hello;
///
///     impl Endpoint for Hello {
///         impl Request for HelloRequest;
///         type Response<'de> = ();
///     }
///
///     /// The endpoints and broadcasts of the `auth` library.
///     include auth as Auth;
/// }
///
/// assert_eq!(auth::Login::ID.as_str(), "auth.Login");
/// assert_eq!(Request::from_id(Hello::ID), Request::Hello);
/// assert_eq!(Request::from_id(auth::Login::ID), Request::Auth(auth::Request::Login));
/// assert_eq!(Event::from_id(auth::Session::ID), Event::Auth(auth::Event::Session));
/// assert_eq!(Request::Auth(auth::Request::Login).id(), auth::Login::ID);
///
/// assert!(Request::IDS.contains(auth::Login::ID));
/// assert_eq!(format!("{:?}", debug_id(auth::Login::ID)), "Auth(Login)");
/// ```
///
/// An id used by both lists fails to compile:
///
/// ```compile_fail
/// use musli::{Decode, Encode};
/// use musli_net_core::api;
///
/// mod auth {
///     # use musli::{Decode, Encode};
///     # use musli_net_core::api;
///     # #[derive(Encode, Decode)]
///     # pub struct HelloRequest;
///     api::define! {
///         // Same default id `"Hello"` as the outer list below.
///         pub type Hello;
///
///         impl Endpoint for Hello {
///             impl Request for HelloRequest;
///             type Response<'de> = bool;
///         }
///     }
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct HelloRequest;
///
/// api::define! {
///     pub type Hello;
///
///     impl Endpoint for Hello {
///         impl Request for HelloRequest;
///         type Response<'de> = ();
///     }
///
///     include auth as Auth;
/// }
/// ```
///
/// <br>
///
/// # Renamed dependencies
///
/// The macro resolves its supporting types through this crate, including when
/// the dependency is renamed or the macro is re-exported. An explicit path can
/// also be supplied with `#![musli(crate = <path>)]`. It must precede all other
/// input and can be specified at most once:
///
/// ```
/// # extern crate musli_net_core as musli_net04;
/// use musli::{Decode, Encode};
///
/// #[derive(Encode, Decode)]
/// pub struct HelloRequest;
///
/// musli_net04::api::define! {
///     #![musli(crate = musli_net04)]
///
///     pub type Hello;
///
///     impl Endpoint for Hello {
///         impl Request for HelloRequest;
///         type Response<'de> = ();
///     }
/// }
/// ```
///
/// The path is used verbatim to refer to the crate, so it can be anything that
/// resolves to it from where the macro is invoked, like `::musli_net04` or
/// `crate::reexports::musli_net`. Note that an `include`d list is unaffected,
/// since it is a path to the other list and not to the crate.
///
/// <br>
///
/// # Examples
///
/// ```
/// use musli::{Decode, Encode};
/// use musli_net_core::api;
///
/// #[derive(Encode, Decode)]
/// pub struct HelloRequest<'de> {
///     pub message: &'de str,
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct HelloResponse<'de> {
///     pub message: &'de str,
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct TickEvent<'de> {
///     pub message: &'de str,
///     pub tick: u32,
/// }
///
/// #[derive(Encode, Decode)]
/// pub struct OwnedTickEvent {
///     pub message: String,
///     pub tick: u32,
/// }
///
/// api::define! {
///     pub type Hello;
///
///     impl Endpoint for Hello {
///         impl<'de> Request for HelloRequest<'de>;
///         type Response<'de> = HelloResponse<'de>;
///     }
///
///     #[musli(id = "tick")]
///     pub type Tick;
///
///     impl Broadcast for Tick {
///         impl Event for OwnedTickEvent;
///         impl<'de> Event for TickEvent<'de>;
///         type Event<'de> = TickEvent<'de>;
///     }
/// }
///
/// assert_eq!(Hello::ID.as_str(), "Hello");
/// assert_eq!(Tick::ID.as_str(), "tick");
/// assert_eq!(format!("{:?}", debug_id(Hello::ID)), "Hello");
/// assert_eq!(format!("{:?}", debug_id(Tick::ID)), "Tick");
/// ```
///
/// [`api::Id`]: <https://docs.rs/musli-net-core/latest/musli_net_core/api/trait.Id.html>
/// [`ws::Handler::Id`]: <https://docs.rs/musli-net/latest/musli_net/ws/trait.Handler.html#associatedtype.Id>
/// [`ws::Handler::or`]: <https://docs.rs/musli-net/latest/musli_net/ws/trait.Handler.html#method.or>
/// [`api::Broadcast`]: <https://docs.rs/musli-net-core/latest/musli_net_core/api/trait.Broadcast.html>
/// [`api::Endpoint`]: <https://docs.rs/musli-net-core/latest/musli_net_core/api/trait.Endpoint.html>
/// [`MessageId`]: <https://docs.rs/musli-net-core/latest/musli_net_core/api/struct.MessageId.html>
/// [`musli::Decode`]: <https://docs.rs/musli/latest/musli/trait.Decode.html>
/// [`musli::Encode`]: <https://docs.rs/musli/latest/musli/trait.Encode.html>
/// [`web::Listener`]: <https://docs.rs/musli-net/latest/musli_net/web/struct.Listener.html>
/// [`web::Request`]: <https://docs.rs/musli-net/latest/musli_net/web/struct.Request.html>
/// [`yew022`]: <https://docs.rs/musli-net/latest/musli_net/yew022/>
/// [`yew023`]: <https://docs.rs/musli-net/latest/musli_net/yew023/>
#[cfg(feature = "alloc")]
#[cfg_attr(doc_cfg, doc(cfg(feature = "alloc")))]
#[macro_export]
macro_rules! define {
    ($($input:tt)*) => {
        $crate::__macros::define! { #![musli(__crate = $crate)] $($input)* }
    };
}
