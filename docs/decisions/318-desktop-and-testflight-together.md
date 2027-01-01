# 2027-01-01 Desktop and TestFlight come out together or not at all, and CI runs only what a change concerns

- A release publishes the desktop app only after the iPhone app is uploaded. If the iPhone part fails, the release stays a draft; if a desktop build or the CI fails, nothing is uploaded to TestFlight. Without a change of the iPhone app TestFlight is skipped and holds nothing up, and with `IOS_TESTFLIGHT` switched off a release is the desktop app alone.
- CI runs a job only if the change concerns it, also on `main`. What no rule covers runs everything.
- On `main` a change is everything since the last commit whose run was green, and not only the last merge: a release trusts a green run, so it has to stand for the whole state, also after a red or cancelled run.
- The iOS checks are part of `ci.yml` and of the required gate. They also run when the host changes, because the core of the phone is tested against a real one.

Why: in 0.7.1 to 0.7.3 the desktop update was out and the iPhone got none, because its upload came last. And a merge that changed only docs ran every test.

Replaces in `docs/decisions/249-faster-ci-and-release.md` that the iPhone app is archived and uploaded after `publish`, and its 3 Windows shards (how many there are is in `docs/architecture.md`). That a signed archive never becomes an artifact stays. Replaces the entry of 2026-12-12 in the archive about separate workflows for iOS, in that of 2026-12-20 about the CI after a merge that it always runs everything and that the iOS checks run only for a change of `ios/`, and in `docs/decisions/241-no-ci-on-drafts.md` only the name `ios.yml`.
