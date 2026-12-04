# ADR-0138: Hosted Windows Linking

## Status

Accepted. Takes effect in release 0.3.0.

## Context

Bug #36: on a fresh Windows 11 install, in a plain `cmd`, `actus run` and
`actus build` failed with `cannot execute linker: program not found`. The
default linker of a hosted `*-windows-msvc` target was `lld-link.exe`, looked up
on `PATH`, and the MSVC and Windows SDK libraries (`libcmt.lib`, `kernel32.lib`,
the UCRT) were read by the linker from the `LIB` environment variable. A release
install provides neither: the Windows archive ships `lib/actus/bin/ld.lld.exe`
but no `lld-link.exe` on `PATH`, and a plain prompt has no `LIB`. CI never saw
the bug because its Windows job runs `VsDevCmd.bat` and puts `lld-link.exe` on
`PATH` before any test.

This is a toolchain decision, not a language one: it adds no participant, role
or state to any Actus program, and changes no ownership or cleanup rule.

## Decision

### The linker

[REQ-CLI-0012] On a Windows host, a hosted `*-windows-msvc` link with no
explicit linker (no `ACTUS_LINKER`, no `build.linker`) uses the bundled
`lib/actus/bin/ld.lld.exe` of the install root, checked for LLD 23.1.2 like the
bundled linker of the freestanding ARM targets (E1880 when it is missing from an
existing toolchain, E1881 when its version is wrong). It is run in the COFF
flavor: `-flavor link` are its first two arguments, because LLD's driver reads
`-flavor` only as its first argument. The choice does not depend on the `llvm`
Cargo feature, so a Cranelift build links the same way. For a source build, the
development fallback of the bundled toolchain root (the prefix of
`ACTUS_LLVM_CONFIG_PATH`) applies to this target as it does to freestanding ARM.
When there is no bundled toolchain at all, the linker stays `lld-link.exe` from
`PATH`. An explicit linker is never replaced.

The bundled linker ships with its own VC runtime DLLs (`VCRUNTIME140.dll`,
`VCRUNTIME140_1.dll`, `MSVCP140.dll`) in `lib/actus/bin` next to
`ld.lld.exe`, so it does not depend on the VC runtime of the system (bug #178).
E1881 names the exit status when its version run fails.

### The libraries

[REQ-CLI-0013] For the MSVC linker flavor on a Windows host, when `LIB` is set
and not empty the link adds nothing: the linker reads `LIB` itself. Otherwise the
compiler adds one `/LIBPATH:` argument for the MSVC toolset directory, one for
the Windows SDK `um` directory and one for the SDK `ucrt` directory, after the
`library_paths` of the manifest and before the libraries.

[REQ-CLI-0014] The MSVC toolset directory is `lib\<arch>` of the first toolset
that has `lib\<arch>\libcmt.lib`, searched in this order: `VCToolsInstallDir`;
then the highest `VC\Tools\MSVC\<version>` of the installation that
`vswhere.exe -latest -products * -requires
Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`
reports (`vswhere.exe` is taken from `%ProgramFiles(x86)%\Microsoft Visual
Studio\Installer`). Versions compare number by number (`14.10` is above `14.9`).

[REQ-CLI-0015] The Windows SDK directories are `um\<arch>` and `ucrt\<arch>` of
the first SDK version that has both `um\<arch>\kernel32.lib` and
`ucrt\<arch>\libucrt.lib`, searched in this order: `WindowsSdkDir` with
`WindowsSDKLibVersion`; then the highest `Lib\<version>` under the Windows Kits
10 root of the registry (`reg.exe query "HKLM\SOFTWARE\Microsoft\Windows
Kits\Installed Roots" /v KitsRoot10`, run as a process); then the highest
`Lib\<version>` under `%ProgramFiles(x86)%\Windows Kits\10`. A newer version
that lacks one of the two files is skipped.

[REQ-CLI-0017] `<arch>` comes from the target: `x86_64` is `x64`, `aarch64` is
`arm64`, `i686` and `i586` are `x86`. A target of another architecture has no
Windows library layout, and with `LIB` not set the link stops with the error of
REQ-CLI-0016.

### The error

[REQ-CLI-0016] When `LIB` is not set and a part is not found, the compiler stops
before it runs the linker with E1883. The message names exactly what is missing
(the MSVC toolset, the Windows SDK, or both), the places searched for each part,
and what to install: "Build Tools for Visual Studio" with the "Desktop
development with C++" workload, which brings the MSVC toolset and a Windows SDK;
a Developer Command Prompt, which sets `LIB`, works too. E1883 is an error of the
machine and names no file.

### Where it lives

The discovery is one module, `src/configuration/msvc/`. Its core takes the
environment values and the answers of `vswhere.exe` and the registry through a
probe and reads only the directory trees they name, so its tests run on every
host with temporary directories. A thin part reads the real environment and runs
`vswhere.exe` and `reg.exe`; no crate is added. The discovery and the bundled
linker apply on a Windows host only; on another host the link plan is unchanged.

## Consequences

- A fresh install links a hosted program from a plain `cmd` once "Build Tools for
  Visual Studio" is installed; nothing else is needed on `PATH`.
- Without those libraries the user gets E1883, naming what to install, and not a
  linker failure.
- A Cranelift build and an LLVM build link the same way on Windows.
- `LIB` set (a Developer Command Prompt, the CI job) keeps working: the
  libraries come from `LIB`, and only the linker program differs.
- The Windows libraries are still Microsoft's, installed by Visual Studio.

## Future work: plan B

A later decision may remove the Visual Studio requirement by shipping
self-contained Windows libraries (an import-library set and a C runtime that
Actus may redistribute, linked by the bundled LLD). Until then the libraries are
found, not bundled. This ADR does not decide it.

## Alternatives Considered

- Ship `lld-link.exe` beside `ld.lld.exe`: a second binary of the same linker,
  and still no libraries. The `-flavor link` argument gives the same linker
  without it.
- Ask the user to run a Developer Command Prompt: it works, and is still allowed,
  but a fresh install must work from a plain prompt.
- Fail with the linker's own `cannot open libcmt.lib`: it names no remedy.
