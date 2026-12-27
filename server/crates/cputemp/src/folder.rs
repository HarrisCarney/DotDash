//! A folder that only administrators and the system can change, for programs that run as either.
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use cputemp_service::Access;
use windows::core::{Owned, BOOL, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_NOT_SUPPORTED, GENERIC_WRITE};
use windows::Win32::Security::Authorization::{SetSecurityInfo, SE_FILE_OBJECT};
use windows::Win32::Security::{
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
    PROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, GetFileInformationByHandle, GetVolumeInformationByHandleW, BY_HANDLE_FILE_INFORMATION,
    CREATE_NEW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, READ_CONTROL, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use crate::outcome::Outcome;

/// Who may do what in the folder and with each file, in SDDL.
#[derive(Clone, Copy)]
pub struct Rules {
    folder: &'static str,
    file: &'static str,
}

/// Owned by the administrators, not by the person: an owner can always change the rules. Others may only look.
pub const ADMINISTRATORS: Rules = Rules {
    folder: "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)",
    file: "O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)",
};

pub struct Folder {
    path: PathBuf,
    rules: Rules,
}

impl Folder {
    /// Also takes an existing folder, and puts its rules right.
    pub fn create(path: PathBuf, rules: Rules) -> Result<Self, Outcome> {
        let access = Access::new(rules.folder)?;
        let name = HSTRING::from(path.as_path());
        unsafe {
            if let Err(problem) = CreateDirectoryW(&name, Some(&access.attributes())) {
                if problem.code() != ERROR_ALREADY_EXISTS.to_hresult() {
                    return Err(problem.into());
                }
            }
            let folder = Owned::new(CreateFileW(
                &name,
                (READ_CONTROL | WRITE_DAC | WRITE_OWNER | FILE_READ_ATTRIBUTES).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )?);
            // A link could lead anywhere, and a drive without permissions protects nothing.
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            GetFileInformationByHandle(*folder, &mut info)?;
            let kind = info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT).0;
            let mut volume = 0;
            GetVolumeInformationByHandleW(*folder, None, None, None, Some(&mut volume), None)?;
            const FILE_PERSISTENT_ACLS: u32 = 8;
            if kind != FILE_ATTRIBUTE_DIRECTORY.0 || volume & FILE_PERSISTENT_ACLS == 0 {
                return Err(Outcome::Windows(ERROR_NOT_SUPPORTED.0 as u16));
            }

            let (mut owner, mut dacl) = (Default::default(), std::ptr::null_mut());
            let (mut present, mut defaulted) = (BOOL(0), BOOL(0));
            GetSecurityDescriptorOwner(access.descriptor(), &mut owner, &mut defaulted)?;
            GetSecurityDescriptorDacl(access.descriptor(), &mut present, &mut dacl, &mut defaulted)?;
            let mut what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
            if !owner.is_invalid() {
                what |= OWNER_SECURITY_INFORMATION;
            }
            SetSecurityInfo(*folder, SE_FILE_OBJECT, what, Some(owner), None, Some(dacl), None).ok()?;
        }
        Ok(Self { path, rules })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Always a new file, so nothing about an old one with that name matters.
    pub fn write(&self, name: &str, contents: &[&[u8]]) -> Result<PathBuf, Outcome> {
        let path = self.path.join(name);
        delete(&path)?;
        let access = Access::new(self.rules.file)?;
        let mut file = unsafe {
            let file = CreateFileW(
                &HSTRING::from(path.as_path()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                Some(&access.attributes()),
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )?;
            File::from_raw_handle(file.0)
        };
        for part in contents {
            file.write_all(part)?;
        }
        file.sync_all()?;
        Ok(path)
    }
}

/// A program that has just ended can still hold on to its file for a moment.
pub fn delete(path: &Path) -> Result<(), Outcome> {
    let start = Instant::now();
    loop {
        match fs::remove_file(path) {
            Err(problem) if problem.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) if start.elapsed() < Duration::from_secs(5) => sleep(Duration::from_millis(100)),
            result => return Ok(result?),
        }
    }
}

/// Windows' own Program Files, Windows or System32. Any program of this user can change the environment, and these three
/// do not follow it. Others do: ProgramData follows SystemDrive.
pub fn known(id: &GUID) -> Result<PathBuf, Outcome> {
    unsafe {
        let text: PWSTR = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = PathBuf::from(HSTRING::from_wide(text.as_wide()).to_os_string());
        CoTaskMemFree(Some(text.0.cast()));
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    /// The owner keeps full control here, so that a normal program can run this.
    const OWNER: Rules = Rules {
        folder: "D:P(A;OICI;FA;;;OW)(A;OICI;0x1200a9;;;BU)",
        file: "D:P(A;;FA;;;OW)(A;;0x1200a9;;;BU)",
    };

    fn rules_of(path: &Path) -> String {
        let text = Command::new("icacls").arg(path).output().unwrap().stdout;
        String::from_utf8_lossy(&text).into_owned()
    }

    #[test]
    fn a_folder_with_its_own_rules() {
        let root = std::env::temp_dir().join(format!("dotdash-folder-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        // Not every folder hands its rules down (GitHub's temporary one does not), so this one is told to.
        let told = Command::new("icacls").arg(&root).args(["/grant", "*S-1-3-4:(OI)(CI)(F)"]).output().unwrap();
        assert!(told.status.success());
        let path = root.join("Dotdash");
        // It exists already, with the rules of the folder it is in, and holds an old file.
        fs::create_dir(&path).unwrap();
        fs::write(path.join("service.exe"), "old and longer").unwrap();
        let before = rules_of(&path);
        assert!(before.contains("(I)"), "inherited to begin with: {before}");

        let folder = Folder::create(path.clone(), OWNER).unwrap();
        let file = folder.write("service.exe", &[b"new", b"er"]).unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"newer");
        for path in [folder.path(), &file] {
            let rules = rules_of(path);
            assert!(!rules.contains("(I)") && rules.contains("(RX)"), "{rules}");
        }
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(delete(&file), Ok(()), "nothing to delete is fine");
    }

    #[test]
    fn not_through_a_link() {
        let path = std::env::temp_dir().join(format!("dotdash-link-{}", std::process::id()));
        let made = Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&path).arg(std::env::temp_dir()).output().unwrap();
        assert!(made.status.success());
        assert!(Folder::create(path.clone(), OWNER).is_err());
        fs::remove_dir(&path).unwrap();
    }

    /// Only an administrator can hand something to the administrators, so for anyone else this has to fail.
    #[test]
    fn a_normal_program_cannot_make_the_real_one() {
        if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
            return;
        }
        let path = std::env::temp_dir().join(format!("dotdash-real-{}", std::process::id()));
        assert!(Folder::create(path.clone(), ADMINISTRATORS).is_err());
        assert!(!path.exists());
    }
}
