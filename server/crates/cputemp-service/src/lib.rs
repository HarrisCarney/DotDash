//! The small system service that reads the CPU's temperature, and what Dotdash needs to talk to it.
//!
//! PawnIO's driver only answers the system and administrators, because its modules can also change power limits and
//! clocks. So this service, and nothing else of Dotdash, uses the driver. It reads three fixed registers and hands out
//! one number. It takes no commands: its pipe can only be read.
//!
//! It runs as the system, so its exe may only ever live where administrators alone can write.

mod access;
mod cpu;
mod pawnio;
mod pipe;

pub use access::Access;
pub use cpu::{Cpu, Driver, Register};
pub use pawnio::PawnIo;
pub use pipe::{decode, finish, serve, Message, PIPE, PIPE_ACCESS};

pub const SERVICE: &str = "DotdashCpuTemp";

/// The licence of the two PawnIO modules inside the service. It goes wherever the service goes.
pub const LICENCE: [&str; 2] = [include_str!("../modules/NOTICE.txt"), include_str!("../modules/COPYING")];
