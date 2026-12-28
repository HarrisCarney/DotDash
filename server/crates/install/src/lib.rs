//! Getting onto a PC, staying up to date, and the one administrator prompt.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod dialog;
mod http;
mod permission;
mod places;
mod process;
mod registry;
mod setup;
mod shortcut;
pub mod update;
mod version;

pub use permission::{permission, request_permission, Permission};
pub use process::on_close;
pub use setup::{on_uninstall, set_starts_with_windows, starts_with_windows};
pub use version::version;

use places::Places;

/// Helper calls. Kept short and checked strictly: the first two run as administrator.
const GRANT: &str = "--grant-permission";
const REVOKE: &str = "--revoke-permission";
const UNINSTALL: &str = "--uninstall";
/// An older version hands its update over with these two, so their meaning must never change.
const FINISH_UPDATE: &str = "--finish-update";
const UPDATED: &str = "--updated";
/// Started by Windows at sign-in: no setup page.
const QUIET: &str = "--quiet";
const PORTABLE: &str = "--portable";

/// What `main` should do after `begin`.
pub enum Next {
    /// Run normally. `first_run` opens the setup page: true whenever a person started Dotdash, false when Windows
    /// started it at sign-in or an update restarted it.
    Run { first_run: bool },
    /// This was a helper call, or the installed copy has been started instead.
    Exit(i32),
}

/// Which copy of Dotdash this is.
struct Here {
    /// None in a portable copy, which installs nothing and does not update itself.
    places: Option<Places>,
    data: PathBuf,
}

static HERE: OnceLock<Here> = OnceLock::new();

fn here() -> &'static Here {
    HERE.get_or_init(|| Here::portable(None))
}

impl Here {
    fn portable(folder: Option<&str>) -> Here {
        let beside = || std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
        Here { places: None, data: folder.map(PathBuf::from).or_else(beside).unwrap_or_else(|| PathBuf::from(".")) }
    }
}

/// Call first in `main`. Handles helper arguments (administrator step, uninstall, after an update) and copies the
/// program to its fixed place when it runs from anywhere else.
///
/// `--portable [folder]` does none of that: settings stay beside the program, or in the folder. Debug builds are always
/// portable, so `cargo run` never installs anything.
pub fn begin(args: &[String]) -> Next {
    let has = |name: &str| args.iter().any(|arg| arg == name);
    let first = args.first().map(String::as_str).unwrap_or_default();
    match first {
        GRANT => return Next::Exit(permission::grant(&args[1..])),
        REVOKE => return Next::Exit(permission::revoke(&args[1..])),
        _ => {}
    }

    let by_a_person = !has(QUIET) && !has(UPDATED);
    if has(PORTABLE) || (cfg!(debug_assertions) && !cfg!(feature = "testing")) {
        let at = args.iter().position(|arg| arg == PORTABLE);
        let folder = at.and_then(|i| args.get(i + 1)).filter(|next| !next.starts_with("--"));
        let _ = HERE.set(Here::portable(folder.map(String::as_str)));
        return Next::Run { first_run: by_a_person };
    }

    let places = match Places::find() {
        Ok(places) => places,
        Err(why) => {
            dialog::say(&format!("Dotdash could not find its folders.\n\n{why}"));
            return Next::Exit(1);
        }
    };
    let here = HERE.get_or_init(|| Here { data: places.data.clone(), places: Some(places) });
    let Some(places) = &here.places else { return Next::Run { first_run: by_a_person } };

    match first {
        FINISH_UPDATE => return Next::Exit(update::finish(places, &args[1..])),
        UNINSTALL => return Next::Exit(setup::uninstall(places, has(QUIET))),
        _ => {}
    }
    if !places.is_this_program() {
        return match setup::install(places) {
            Ok(()) => Next::Exit(0),
            Err(why) => {
                dialog::say(&format!("Dotdash could not be installed.\n\n{why}"));
                Next::Exit(1)
            }
        };
    }
    setup::tidy(places);
    process::listen_for_close(places);
    if first == UPDATED {
        update::remember_who_waits(args.get(1));
    }
    Next::Run { first_run: by_a_person }
}

/// Where settings live, created if missing.
pub fn data_dir() -> PathBuf {
    let data = here().data.clone();
    let _ = std::fs::create_dir_all(&data);
    data
}

/// How the trial program should behave. Read once, because during an update another version's file takes its place.
#[cfg(feature = "testing")]
pub fn does() -> Option<String> {
    static DOES: OnceLock<Option<String>> = OnceLock::new();
    DOES.get_or_init(|| version::trailer("does")).clone()
}
