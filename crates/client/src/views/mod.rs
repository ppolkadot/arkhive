pub mod accounts;
pub mod editor;
pub mod login;
pub mod search;
pub mod status;
pub mod viewer;

pub enum Load<T> {
    Empty,
    Loading,
    Ready(T),
    Failed(crate::net::NetError),
}
