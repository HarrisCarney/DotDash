# Releasing Dotdash

GitHub builds, scans, signs and publishes every release. Your part is a version number and a tag.

## Once

1. **Hide your email address, before the first push.** On GitHub, open Settings > Emails, tick "Keep my email addresses private", and copy the address ending in `@users.noreply.github.com`. Put it in new commits and in all the old ones, after every branch is merged:

   ```
   git config user.email "<that address>"
   git filter-branch --env-filter 'export GIT_AUTHOR_EMAIL="<that address>" GIT_COMMITTER_EMAIL="<that address>"' -- main
   git log main --format="%ae %ce" | sort | uniq
   ```

   Run these in Git Bash. The last one must show only that address. `CLAUDE.md` and `docs/plan.md` describe your PC and will be public too, so read them first.

2. **Make the key pair.** In `server/`:

   ```
   cargo run -p sign -- new-key "<a file outside this folder>" crates/install/release-key.txt
   ```

   The first file is the private key. Keep it secret, with a copy in your password manager. If you lose it, no installed Dotdash can be updated any more. The second file is the public key: commit it. Until it is there, Dotdash does not look for updates.

3. **Create a public repository** on GitHub and push `main`. It has to be public, or your friends could not download anything. Add a licence file of your own: without one, nobody else may use the code, and SignPath (below) asks for one.

4. **Add the secret.** In the repository: Settings > Secrets and variables > Actions > New repository secret. Name it `DOTDASH_RELEASE_KEY` and paste the text from the private key file.

## Each release

1. Change `version` in `server/Cargo.toml`, run `cargo check` in `server/` so `Cargo.lock` follows, then commit and push.
2. Wait until "Build and test" is green under Actions.
3. Tag it with the same version and push the tag:

   ```
   git tag v0.2.0
   git push origin v0.2.0
   ```

The release appears by itself, with `Dotdash.exe`, its signature, checksums and the licences. Installed copies find it within a day. If the tag and `server/Cargo.toml` differ, nothing is published.

Never replace the files of a published release. If one is bad, publish a higher version: Dotdash never goes back to a lower one, except when the new one does not start.

## When Windows warns

Dotdash is not signed with a certificate Windows knows, so two things can happen.

- **"Windows protected your PC"** on a first download. This is expected.
- **Microsoft Defender calls it malware.** This happened on 2026-12-23 to the test programs, as `Trojan:Win32/Bearfoos.A!ml`. The `ml` means a guess by its machine learning, not a known virus. A new, unsigned program that copies itself, replaces its own file and starts with Windows looks a lot like one.

The release workflow has Defender scan the exe and stops when it is flagged. That helps, but proves little: the test programs were also clean in such a scan, and were stopped only once they ran.

If a release is flagged:

1. Do not publish it. If it is already out, delete the release.
2. Report it at <https://www.microsoft.com/en-us/wdsi/filesubmission>, as a software developer, with the name Defender gave it. An answer can take days.
3. Never ask people to turn off their protection or make an exception, and do not hide things in the program to get past it.

**The real fix is a signature Windows trusts.** The [SignPath Foundation](https://signpath.org) signs open source programs for free. You apply at <https://signpath.org/apply> after the first release. Their [terms](https://signpath.org/terms) ask for, among other things:

- an open source licence on the whole project
- a page with a "Code signing policy" and a privacy line
- two-step sign-in on GitHub and SignPath
- your approval for each release
- telling people before the program changes their system
- a way to remove it

The certificate names SignPath Foundation as the publisher. Their signature has to go on after "Build the exe" and before "Sign" in `release.yml`, because Dotdash's own signature covers the finished file.

`crates/install/tests/whole.rs` runs real programs that install and replace themselves. Leave that test to GitHub. On your PC, `cargo test --workspace` tests the same steps with text files in place of programs.

## Licences of what is inside

| What | Licence | What it asks |
| --- | --- | --- |
| [dithercn](https://github.com/opencoredev/dithercn/blob/main/LICENSE) | MIT, so clear | Keep its notice with every copy |
| [Outfit](https://github.com/Outfitio/Outfit-Fonts/blob/main/OFL.txt) | SIL Open Font License 1.1 | Keep its licence with every copy, do not sell the font by itself |
| [qrcode-generator](https://github.com/kazuhikoarase/qrcode-generator) | MIT | Keep its notice with every copy |
| ed25519-dalek, curve25519-dalek, subtle | BSD, 3 clauses | Keep their notices with every copy |

Checked on 2026-12-23. These notices are in `server/crates/install/licences.txt` and `server/assets/outfit-license.txt`, and each release has them as `Licences.txt`.

The other libraries (React, Radix and the rest in `web/package-lock.json` and `server/Cargo.lock`) allow this use too, nearly all under MIT. Their notices are **not** in `Licences.txt` yet and should be before the first release.
