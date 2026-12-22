//! Windows 的实现。

mod float;
mod input;
mod material;
mod place;
mod toast;
mod topmost;

pub use float::{float_handle, place_window};
pub use input::{last_input_at, locked};
pub use material::apply_material;
pub use place::{Place, place_of, put_back};
pub use toast::notify_with_actions;
