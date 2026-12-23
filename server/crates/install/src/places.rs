//! Where everything goes.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Places {
    /// The program's own folder. It never moves, so the firewall rule keeps working after updates.
    pub program: PathBuf,
    pub data: PathBuf,
    pub start_menu: PathBuf,
    pub startup: PathBuf,
    pub temporary: PathBuf,
}

impl Places {
    #[cfg(not(any(test, feature = "testing")))]
    pub fn find() -> Result<Places, String> {
        use windows::Win32::UI::Shell::*;
        Ok(Places {
            program: known(&FOLDERID_UserProgramFiles)?.join("Dotdash"),
            data: known(&FOLDERID_RoamingAppData)?.join("Dotdash"),
            start_menu: known(&FOLDERID_Programs)?,
            startup: known(&FOLDERID_Startup)?,
            temporary: std::env::temp_dir(),
        })
    }

    /// Tests must say where, or nothing happens: a test build never knows the real folders.
    #[cfg(any(test, feature = "testing"))]
    pub fn find() -> Result<Places, String> {
        let root = std::env::var_os("DOTDASH_TEST_ROOT").ok_or("DOTDASH_TEST_ROOT is not set")?;
        Ok(Places::under(Path::new(&root)))
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn under(root: &Path) -> Places {
        let folder = |name: &str| {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            folder
        };
        Places {
            program: folder("Programs").join("Dotdash"),
            data: folder("AppData").join("Dotdash"),
            start_menu: folder("Start Menu"),
            startup: folder("Startup"),
            temporary: folder("Temporary"),
        }
    }

    pub fn exe(&self) -> PathBuf {
        self.program.join("Dotdash.exe")
    }
    /// Downloaded or copied, not in use yet.
    pub fn new_exe(&self) -> PathBuf {
        self.program.join("Dotdash.new.exe")
    }
    /// The version before this one, to go back to.
    pub fn old_exe(&self) -> PathBuf {
        self.program.join("Dotdash.old.exe")
    }
    /// A version that did not start, on its way out.
    pub fn bad_exe(&self) -> PathBuf {
        self.program.join("Dotdash.bad.exe")
    }
    pub fn start_menu_shortcut(&self) -> PathBuf {
        self.start_menu.join("Dotdash.lnk")
    }
    pub fn startup_shortcut(&self) -> PathBuf {
        self.startup.join("Dotdash.lnk")
    }

    pub fn is_this_program(&self) -> bool {
        std::env::current_exe().is_ok_and(|exe| same_file(&exe, &self.exe()))
    }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
    }
}

#[cfg(not(any(test, feature = "testing")))]
fn known(id: &windows::core::GUID) -> Result<PathBuf, String> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    unsafe {
        let text = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| e.message())?;
        let path = text.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(text.0 as _));
        Ok(PathBuf::from(path?))
    }
}
