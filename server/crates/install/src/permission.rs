//! What needs an administrator, once: counting frames (membership of Performance Log Users) and the firewall.
use std::path::Path;

use windows::core::{Interface, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::NetworkManagement::{NetManagement::*, WindowsFirewall::*};
use windows::Win32::Security::{Authorization::*, *};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;

use crate::places::{same_file, Places};
use crate::shortcut::Com;
use crate::{here, REVOKE};

/// Performance Log Users. Its name differs per language, this number does not.
const LOG_USERS: &str = "S-1-5-32-559";
const ADMINISTRATORS: &str = "S-1-5-32-544";
const RULES: [&str; 2] = ["Dotdash (dashboard)", "Dotdash (panel.local)"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Granted,
    /// Granted, but this sign-in started before it was.
    NeedsSignOut,
    Missing,
}

pub fn permission() -> Permission {
    if token_has(LOG_USERS) || token_has(ADMINISTRATORS) {
        return Permission::Granted;
    }
    match this_user() {
        Some(user) if is_member(&user) => Permission::NeedsSignOut,
        _ => Permission::Missing,
    }
}

/// Shows Windows' administrator prompt and waits for the answer.
pub fn request_permission() -> Result<(), String> {
    let user = this_user().ok_or("Windows did not say who you are")?;
    let member_before = is_member(&user);
    let port = port(&here().data);
    run_as_administrator(&format!("{} {user} {port}", crate::GRANT))?;
    if !member_before && is_member(&user) {
        // So that removing Dotdash only takes away what it added.
        let _ = std::fs::write(crate::data_dir().join("permission.json"), r#"{"group":true}"#);
    }
    Ok(())
}

/// Takes the permission and the firewall rules away again. False when that did not happen.
pub fn undo(places: &Places) -> bool {
    let added = places.data.join("permission.json").exists();
    if !added && !has_rules() {
        return true;
    }
    let user = if added { this_user().unwrap_or_default() } else { String::new() };
    run_as_administrator(format!("{REVOKE} {user}").trim_end()).is_ok()
}

/// The port in the settings, which the firewall rule needs.
fn port(data: &Path) -> u16 {
    let settings = std::fs::read(data.join("config.json")).ok();
    let settings: Option<serde_json::Value> = settings.and_then(|bytes| serde_json::from_slice(&bytes).ok());
    settings.and_then(|s| s.get("port")?.as_u64()).and_then(|port| u16::try_from(port).ok()).filter(|port| *port != 0).unwrap_or(8765)
}

/// Tests never get to the prompt.
#[cfg(any(test, feature = "testing"))]
fn run_as_administrator(arguments: &str) -> Result<(), String> {
    println!("ADMINISTRATOR: {arguments}");
    match std::env::var("DOTDASH_TEST_ADMINISTRATOR").as_deref() {
        Ok("yes") => Ok(()),
        _ => Err(DECLINED.into()),
    }
}

const DECLINED: &str = "You chose No, so nothing was changed. Try again whenever you like.";

#[cfg(not(any(test, feature = "testing")))]
fn run_as_administrator(arguments: &str) -> Result<(), String> {
    use std::time::Duration;
    use windows::core::w;
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};

    let _com = Com::start();
    let exe = HSTRING::from(std::env::current_exe().map_err(|e| e.to_string())?.as_path());
    let arguments = HSTRING::from(arguments);
    let mut call = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut call).map_err(|e| if e.code() == ERROR_CANCELLED.to_hresult() { DECLINED.to_string() } else { e.message() })?;
        let helper = crate::process::Handle(call.hProcess);
        if !helper.wait(Duration::from_secs(60)) {
            return Err("Windows took too long. Try again.".into());
        }
        let mut code = 1;
        let _ = GetExitCodeProcess(helper.0, &mut code);
        match code {
            0 => Ok(()),
            2 => Err("Windows would not add you to the group Performance Log Users".into()),
            3 => Err("Windows would not add the firewall rule".into()),
            _ => Err("Windows would not make the change".into()),
        }
    }
}

// ---------- the administrator's side ----------

/// `--grant-permission <user> <port>`. Anything unexpected changes nothing.
pub fn grant(args: &[String]) -> i32 {
    let Some((user, port)) = grant_arguments(args) else { return 1 };
    let Ok(exe) = std::env::current_exe() else { return 1 };
    if !change_member(&user, true) {
        return 2;
    }
    if add_rules(&exe, port).is_err() {
        return 3;
    }
    0
}

/// `--revoke-permission [user]`
pub fn revoke(args: &[String]) -> i32 {
    let user = match args {
        [] => None,
        [user] if is_person(user) => Some(user),
        _ => return 1,
    };
    let rules = remove_rules().is_ok();
    if user.is_none_or(|user| change_member(user, false)) && rules { 0 } else { 2 }
}

fn grant_arguments(args: &[String]) -> Option<(String, u16)> {
    let [user, port] = args else { return None };
    let plain = !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit());
    let port = plain.then(|| port.parse::<u16>().ok()).flatten().filter(|port| *port == 80 || *port >= 1024)?;
    is_person(user).then(|| (user.clone(), port))
}

/// An existing account of a person: not a group, not a service, not made-up text.
fn is_person(user: &str) -> bool {
    let shape = user.starts_with("S-1-") && user.len() < 190 && user[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-');
    shape && Sid::parse(user).and_then(|sid| sid.account()).is_some_and(|(_, kind)| kind == SidTypeUser)
}

fn change_member(user: &str, add: bool) -> bool {
    let (Some(sid), Some((group, _))) = (Sid::parse(user), Sid::parse(LOG_USERS).and_then(|sid| sid.account())) else { return false };
    let member = LOCALGROUP_MEMBERS_INFO_0 { lgrmi0_sid: sid.0 };
    let (group, member) = (HSTRING::from(group), &member as *const _ as *const u8);
    let done = unsafe {
        if add { NetLocalGroupAddMembers(PCWSTR::null(), &group, 0, member, 1) } else { NetLocalGroupDelMembers(PCWSTR::null(), &group, 0, member, 1) }
    };
    // Already in it, or already out of it, is just as good.
    done == 0 || done == if add { ERROR_MEMBER_IN_ALIAS.0 } else { ERROR_MEMBER_NOT_IN_ALIAS.0 }
}

fn firewall() -> windows::core::Result<INetFwRules> {
    unsafe { CoCreateInstance::<_, INetFwPolicy2>(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?.Rules() }
}

fn has_rules() -> bool {
    let _com = Com::start();
    firewall().is_ok_and(|rules| RULES.iter().any(|name| unsafe { rules.Item(&BSTR::from(*name)) }.is_ok()))
}

fn add_rules(exe: &Path, port: u16) -> windows::core::Result<()> {
    let _com = Com::start();
    let rules = firewall()?;
    remove_ours(&rules);
    allow_again(&rules, exe);
    let web = if port == 80 { "80".into() } else { format!("{port},80") };
    unsafe {
        rules.Add(&rule(RULES[0], exe, NET_FW_IP_PROTOCOL_TCP, &web)?)?;
        rules.Add(&rule(RULES[1], exe, NET_FW_IP_PROTOCOL_UDP, "5353")?)
    }
}

fn remove_rules() -> windows::core::Result<()> {
    let _com = Com::start();
    remove_ours(&firewall()?);
    Ok(())
}

fn remove_ours(rules: &INetFwRules) {
    for name in RULES.map(BSTR::from) {
        // One at a time: Windows keeps several rules of the same name.
        for _ in 0..10 {
            unsafe {
                if rules.Item(&name).is_err() || rules.Remove(&name).is_err() {
                    break;
                }
            }
        }
    }
}

/// Lets this program, and nothing else, be reached from networks marked private.
fn rule(name: &str, exe: &Path, protocol: NET_FW_IP_PROTOCOL, ports: &str) -> windows::core::Result<INetFwRule> {
    unsafe {
        let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_INPROC_SERVER)?;
        rule.SetName(&BSTR::from(name))?;
        rule.SetDescription(&BSTR::from("Lets devices on your home network open the Dotdash dashboard."))?;
        rule.SetApplicationName(&BSTR::from(exe.to_string_lossy().as_ref()))?;
        rule.SetProtocol(protocol.0)?;
        rule.SetLocalPorts(&BSTR::from(ports))?;
        rule.SetDirection(NET_FW_RULE_DIR_IN)?;
        rule.SetAction(NET_FW_ACTION_ALLOW)?;
        rule.SetProfiles(NET_FW_PROFILE2_PRIVATE.0)?;
        rule.SetEnabled(VARIANT_TRUE)?;
        Ok(rule)
    }
}

/// Closing Windows' own firewall question leaves rules that block the program, and those win. Turns them off.
fn allow_again(rules: &INetFwRules, exe: &Path) {
    for rule in blocks(rules, exe) {
        unsafe {
            let _ = rule.SetEnabled(VARIANT_FALSE);
        }
    }
}

fn blocks(rules: &INetFwRules, exe: &Path) -> Vec<INetFwRule> {
    let mut found = Vec::new();
    unsafe {
        let Ok(list) = rules._NewEnum().and_then(|list| list.cast::<IEnumVARIANT>()) else { return found };
        loop {
            let (mut item, mut got) = ([VARIANT::default()], 0);
            if list.Next(&mut item, &mut got).is_err() || got == 0 {
                return found;
            }
            let Ok(rule) = IDispatch::try_from(&item[0]).and_then(|item| item.cast::<INetFwRule>()) else { continue };
            let ours = rule.Action() == Ok(NET_FW_ACTION_BLOCK)
                && rule.Direction() == Ok(NET_FW_RULE_DIR_IN)
                && rule.ApplicationName().is_ok_and(|name| !name.is_empty() && same_file(Path::new(&String::from_utf16_lossy(&name)), exe));
            if ours {
                found.push(rule);
            }
        }
    }
}

// ---------- accounts ----------

/// An account's number, in memory that Windows gave out.
struct Sid(PSID);

impl Drop for Sid {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0 .0)));
        }
    }
}

impl Sid {
    fn parse(text: &str) -> Option<Sid> {
        let mut sid = PSID::default();
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &mut sid) }.ok()?;
        Some(Sid(sid))
    }

    /// Its name on this PC, and what sort of account it is.
    fn account(&self) -> Option<(String, SID_NAME_USE)> {
        let (mut name, mut domain) = ([0u16; 512], [0u16; 512]);
        let (mut name_length, mut domain_length) = (512, 512);
        let mut kind = SID_NAME_USE::default();
        unsafe {
            LookupAccountSidW(PCWSTR::null(), self.0, Some(PWSTR(name.as_mut_ptr())), &mut name_length, Some(PWSTR(domain.as_mut_ptr())), &mut domain_length, &mut kind)
        }
        .ok()?;
        Some((String::from_utf16_lossy(&name[..name_length as usize]), kind))
    }
}

fn text_of(sid: PSID) -> Option<String> {
    unsafe {
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(sid, &mut text).ok()?;
        let copy = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0 as _)));
        copy
    }
}

/// Whether this program, as signed in now, acts for the group. An administrator who was not asked for does not count.
fn token_has(group: &str) -> bool {
    let Some(sid) = Sid::parse(group) else { return false };
    let mut member = windows::core::BOOL(0);
    unsafe { CheckTokenMembership(None, sid.0, &mut member) }.is_ok() && member.as_bool()
}

fn this_user() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = crate::process::Handle(token);
        let mut data = [0u64; 64];
        let mut size = 0;
        GetTokenInformation(token.0, TokenUser, Some(data.as_mut_ptr() as _), size_of_val(&data) as u32, &mut size).ok()?;
        text_of((*(data.as_ptr() as *const TOKEN_USER)).User.Sid)
    }
}

fn is_member(user: &str) -> bool {
    let Some((group, _)) = Sid::parse(LOG_USERS).and_then(|sid| sid.account()) else { return false };
    unsafe {
        let (mut data, mut count, mut total) = (std::ptr::null_mut(), 0, 0);
        if NetLocalGroupGetMembers(PCWSTR::null(), &HSTRING::from(group), 0, &mut data, MAX_PREFERRED_LENGTH, &mut count, &mut total, None) != 0 || data.is_null() {
            return false;
        }
        let members = std::slice::from_raw_parts(data as *const LOCALGROUP_MEMBERS_INFO_0, count as usize);
        let found = members.iter().any(|member| text_of(member.lgrmi0_sid).as_deref() == Some(user));
        NetApiBufferFree(Some(data as _));
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|text| text.to_string()).collect()
    }

    #[test]
    fn the_administrator_step_only_takes_what_it_expects() {
        let me = this_user().unwrap();
        assert_eq!(grant_arguments(&args(&[&me, "8765"])), Some((me.clone(), 8765)));
        assert_eq!(grant_arguments(&args(&[&me, "80"])), Some((me.clone(), 80)));
        for port in ["0", "22", "1023", "65536", "8765,1-65535", "+8765", "", " 8765", "*"] {
            assert_eq!(grant_arguments(&args(&[&me, port])), None, "{port}");
        }
        assert_eq!(grant_arguments(&args(&[&me])), None);
        assert_eq!(grant_arguments(&args(&[&me, "8765", "more"])), None);
        // Groups, services, everyone, an account that does not exist, a name.
        for user in [ADMINISTRATORS, "S-1-5-18", "S-1-1-0", "S-1-5-21-1-2-3-4", "harry", "BA", "", "S-1-", &format!("{me} /add")] {
            assert!(!is_person(user), "{user}");
        }
    }

    #[test]
    fn knows_the_group_and_its_members() {
        assert!(matches!(Sid::parse(LOG_USERS).and_then(|sid| sid.account()), Some((_, kind)) if kind == SidTypeAlias));
        let me = this_user().unwrap();
        // Reading only: whatever the answer is, the two ways of asking must agree.
        let expected = if token_has(LOG_USERS) || token_has(ADMINISTRATORS) {
            Permission::Granted
        } else if is_member(&me) {
            Permission::NeedsSignOut
        } else {
            Permission::Missing
        };
        assert_eq!(permission(), expected);
        assert!(!is_member("S-1-5-21-1-2-3-4"));
    }

    /// Makes the rules without adding them, which would need an administrator.
    #[test]
    fn makes_rules_the_firewall_accepts() {
        let _com = Com::start();
        // They are there already on a PC where Dotdash is installed.
        let before = has_rules();
        let exe = std::env::current_exe().unwrap();
        let web = rule(RULES[0], &exe, NET_FW_IP_PROTOCOL_TCP, "8765,80").unwrap();
        unsafe {
            assert_eq!(web.LocalPorts().unwrap(), "8765,80");
            assert_eq!(web.Profiles().unwrap(), NET_FW_PROFILE2_PRIVATE.0);
            assert_eq!(web.Protocol().unwrap(), 6);
        }
        assert!(rule(RULES[1], &exe, NET_FW_IP_PROTOCOL_UDP, "5353").is_ok());
        // Reads every rule on this PC. None can be about a test program.
        assert!(blocks(&firewall().unwrap(), &exe).is_empty());
        assert_eq!(has_rules(), before);
    }

    #[test]
    fn reads_the_port() {
        let folder = std::env::temp_dir().join(format!("dotdash-port-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let with = |text: &str| {
            std::fs::write(folder.join("config.json"), text).unwrap();
            port(&folder)
        };
        assert_eq!(with(r#"{"port":9000}"#), 9000);
        assert_eq!(with(r#"{"port":0}"#), 8765);
        assert_eq!(with(r#"{"port":70000}"#), 8765);
        assert_eq!(with("nonsense"), 8765);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(port(&folder), 8765);
    }
}
