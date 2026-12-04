#!/usr/bin/env python3
"""Self-checks of the Windows runtime DLL placement and dependency rule (bug #178).

Run with `python3 scripts/release/test_archive_runtime.py`; no Windows host needed.
"""

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import package_user_archive
import verify_user_archive


class DependencyRule(unittest.TestCase):
    def test_runtime_dll_missing_next_to_the_executable_is_reported(self) -> None:
        imports = ["KERNEL32.dll", "MSVCP140.dll", "VCRUNTIME140.dll", "api-ms-win-crt-heap-l1-1-0.dll"]
        self.assertEqual(
            verify_user_archive.undeclared_dependencies(imports, ["ld.lld.exe"]),
            ["MSVCP140.dll", "VCRUNTIME140.dll"],
        )

    def test_runtime_dlls_in_the_same_directory_satisfy_the_rule(self) -> None:
        imports = ["KERNEL32.dll", "MSVCP140.dll", "VCRUNTIME140_1.dll", "ucrtbase.dll"]
        listing = ["ld.lld.exe", "msvcp140.dll", "vcruntime140_1.dll"]
        self.assertEqual(verify_user_archive.undeclared_dependencies(imports, listing), [])

    def test_dumpbin_output_is_parsed_to_dll_names(self) -> None:
        output = (
            "Dump of file ld.lld.exe\n\nFile Type: EXECUTABLE IMAGE\n\n"
            "  Image has the following dependencies:\n\n    KERNEL32.dll\n    MSVCP140.dll\n\n  Summary\n\n        1000 .data\n"
        )
        self.assertEqual(verify_user_archive.parse_dumpbin_dependents(output), ["KERNEL32.dll", "MSVCP140.dll"])


class DllPlacement(unittest.TestCase):
    def test_runtime_set_is_copied_next_to_both_executables(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            redist = Path(temporary) / "redist/x64/Microsoft.VC143.CRT"
            redist.mkdir(parents=True)
            names = ("VCRUNTIME140.dll", "VCRUNTIME140_1.dll", "MSVCP140.dll")
            for name in names:
                (redist / name).write_bytes(b"MZ")
            stage = Path(temporary) / "stage"
            package_user_archive.copy_windows_runtime(stage, redist)
            for name in names:
                self.assertTrue((stage / "bin" / name).is_file(), name)
                self.assertTrue((stage / "lib/actus/bin" / name).is_file(), name)


if __name__ == "__main__":
    unittest.main()
