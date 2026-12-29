# Windows releases

The Windows workflow runs the locked Rust tests and builds the x64 VST3, standalone and installer. It verifies the MSI manifest and hashes, then runs Smoke with --library and --ci and checks the embedded MSI and setup UI. Tests use bundled instruments in an isolated empty library. Full sample and hardware comparison tests require external fixtures and are left to local runs.

- Pull requests to main and manual runs produce a 14-day Actions artifact after tests pass.
- Each push to main publishes a separate GitHub pre-release. Its version is the next patch after the highest stable tag (initially 0.1.1), followed by -beta.N where N is the workflow run number. These releases do not change Latest.
- To release a tested commit, push an unused stable tag such as v0.1.2 pointing to that commit. The workflow rebuilds the tagged sources, tests the installer and publishes it as a regular release. Use a new tag for corrections and leave published tags intact.

Only the publish job has write permission. It uses the GitHub token provided to the run and never executes the downloaded installer. Release assets are the installer and its SHA-256 file. GitHub provides source archives for the same tag. No signing certificate is configured.

For a local rehearsal from PowerShell 7 in a prepared checkout, use a fresh work directory and the dependency revisions in the README.

```powershell
$work = Join-Path $env:TEMP ("ember-" + [guid]::NewGuid())
.\packaging\build.ps1 -Work $work -Version 0.1.2 -Beta 1
.\packaging\test-offline.ps1 -Work $work -Setup .\dist\Ember-Stage-0.1.2-beta.1-win-x64-Setup.exe
```
