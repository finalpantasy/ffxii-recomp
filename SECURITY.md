# Security policy

## Supported versions

Only the latest commit on `main` is supported. No packaged releases exist yet, so fixes land on `main` and nowhere else.

## What counts

- A mod (Luau or WebAssembly) that escapes its sandbox: reads or writes host files outside its mod folder, opens network connections, or starts processes.
- A crafted mod package, save file or `mod.ini` that makes the runtime run code it should not.
- Release tooling that would publish game files or personal data.

Native DLL mods are different. They are trusted by design and run with full access, so a native mod doing harmful things is not a vulnerability in this project.

## Reporting

Use GitHub's private vulnerability reporting: open the repository's **Security** tab and choose **Report a vulnerability**. Never open a public issue for a sandbox escape. Expect a reply within a week.
