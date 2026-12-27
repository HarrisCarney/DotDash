# Dotdash

Turns an iPad or phone into a dashboard for your PC. It shows FPS, CPU use, GPU use and temperatures while you play, and has buttons for your mic, volume and apps. The iPad only needs its browser.

It is one program for Windows 10 and 11, 64-bit. Nothing else to install, no account.

## Download

**[Download Dotdash.exe](../../releases/latest/download/Dotdash.exe)** (or see [all versions](../../releases)).

### "Windows protected your PC"

Windows will probably show this the first time. It means Windows does not know this program: it is new, and it is not signed with a certificate, which costs money every year. It does not mean Windows found something bad, but it also cannot tell you that the program is safe.

If you trust where you got it, choose **More info**, then **Run anyway**. If you are not sure, don't. The code is all here to read, and `checksums.txt` beside each release shows whether your download is the file that was published.

### If Windows Security removes it

New, unsigned programs that update themselves are sometimes mistaken for malware. If that happens, leave your protection on and do not make an exception for Dotdash. Please [report it here](../../issues) with the name Windows gave it, and wait for a version that passes.

## Set it up

1. **Run Dotdash.exe.** It installs itself for your account only and opens the setup page in your browser. From then on it lives in an icon by the clock.
2. **Choose "Finish setup"** and approve the one administrator prompt. Then sign out of Windows and back in once, or the FPS stays empty.
3. **Open `panel.local` on the iPad**, or scan the QR code on the setup page. The iPad has to be on the same Wi-Fi as the PC, and Windows must treat that network as private.

With a second PC on the same Wi-Fi, that one is `panel2.local`. Each setup page shows its own address.

Anyone on your Wi-Fi can open the dashboard, without a password. They could see its readings, mute your mic, change the volume and open the apps on your list. Choosing those apps is only possible on the PC itself.

## What it changes on your PC

- It copies itself to `%LOCALAPPDATA%\Programs\Dotdash`, with an entry in the Start menu and in Settings > Apps.
- It keeps its settings in `%APPDATA%\Dotdash`.
- After the administrator prompt, your account may count frames (Windows calls this the group Performance Log Users), and the firewall lets devices on private networks reach Dotdash and nothing else.
- It starts with Windows only if you turn that on.

It puts nothing inside your games, and it installs no driver unless you ask for one:

### CPU temperature (optional)

Windows does not offer the CPU temperature to normal programs. If MSI Afterburner is running, Dotdash shows Afterburner's reading. Without it, you can turn on Dotdash's own reading on the setup page. It is off at first, because it downloads and installs a driver called [PawnIO](https://pawnio.eu) and a small service in `Program Files\Dotdash` that reads this one number.

FACEIT has refused to start games while PawnIO was installed, more than once, until PawnIO updates fixed it. We found no confirmed bans, but no anti-cheat company has said it is safe either. Turning it off removes the service, and PawnIO too, unless another program may need it.

## Updates and privacy

Once a day, Dotdash asks GitHub whether there is a newer version. It only installs one with the right signature, never during a game, and goes back to the previous version if the new one does not start. You can turn this off on the setup page.

Asking GitHub is the only thing it does on the internet, besides downloading PawnIO from there if you turn that on. Your readings stay on your own network.

## Remove it

Open **Settings > Apps > Installed apps**, find Dotdash and choose **Uninstall**. It asks whether to keep your settings. It also shows the administrator prompt again, to take back the firewall rule and the permission, and once more if you had turned on the CPU temperature. The program file itself goes to your temporary files, because a running program cannot delete itself.

## Licences

Dotdash is under the [MIT licence](LICENSE). Made with [dithercn](https://github.com/opencoredev/dithercn) (MIT), [Outfit](https://github.com/Outfitio/Outfit-Fonts) (SIL Open Font License) and [qrcode-generator](https://github.com/kazuhikoarase/qrcode-generator) (MIT). Their notices, and those of the smaller libraries, are in `Licences.txt` beside each release.
