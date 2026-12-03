#!/usr/bin/env python3
"""Tests nsis-files.py on a mock stage: the uninstaller and the held-file
check cover exactly the files the setup installs. Run by scripts/check.sh."""

import importlib.util
import os
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("nsis_files", os.path.join(HERE, "nsis-files.py"))
nsis_files = importlib.util.module_from_spec(spec)
spec.loader.exec_module(nsis_files)


def macro(nsh, name):
    start = nsh.index(f"!macro {name}\n")
    return nsh[start : nsh.index("!macroend\n", start) + len("!macroend\n")]


class NsisFilesTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root = os.path.join(self.temp.name, "stage")
        os.makedirs(os.path.join(root, "docs", "img"))
        for name in ["qconvoy.exe", "$mock.txt", os.path.join("docs", "guide.html"),
                     os.path.join("docs", "img", "a.png")]:
            with open(os.path.join(root, name), "w", encoding="utf-8") as f:
                f.write("mock")
        self.root = root
        self.nsh = nsis_files.render(root)

    def test_install_lists_each_file_under_its_folder(self):
        r = self.root.replace("$", "$$")
        self.assertEqual(
            macro(self.nsh, "QCONVOY_INSTALL_FILES"),
            "!macro QCONVOY_INSTALL_FILES\n"
            '  SetOutPath "$INSTDIR"\n'
            f'  File "{r}/$$mock.txt"\n'
            '  SetOutPath "$INSTDIR\\docs"\n'
            f'  File "{r}/docs/guide.html"\n'
            '  SetOutPath "$INSTDIR\\docs\\img"\n'
            f'  File "{r}/docs/img/a.png"\n'
            '  SetOutPath "$INSTDIR"\n'
            f'  File "{r}/qconvoy.exe"\n'
            '  SetOutPath "$INSTDIR"\n'
            "!macroend\n",
        )

    def test_uninstall_deletes_each_file_then_each_folder_deepest_first(self):
        self.assertEqual(
            macro(self.nsh, "QCONVOY_UNINSTALL_FILES"),
            "!macro QCONVOY_UNINSTALL_FILES\n"
            '  Delete /REBOOTOK "$INSTDIR\\$$mock.txt"\n'
            '  Delete /REBOOTOK "$INSTDIR\\docs\\guide.html"\n'
            '  Delete /REBOOTOK "$INSTDIR\\docs\\img\\a.png"\n'
            '  Delete /REBOOTOK "$INSTDIR\\qconvoy.exe"\n'
            '  RMDir /REBOOTOK "$INSTDIR\\docs\\img"\n'
            '  RMDir /REBOOTOK "$INSTDIR\\docs"\n'
            "!macroend\n",
        )

    def test_uninstall_and_held_check_cover_the_installed_files(self):
        installed, folder = set(), None
        for line in macro(self.nsh, "QCONVOY_INSTALL_FILES").splitlines():
            line = line.strip()
            if line.startswith("SetOutPath "):
                folder = line.split('"')[1]
            elif line.startswith("File "):
                installed.add(folder + "\\" + line.split('"')[1].rsplit("/", 1)[1])
        deleted = {
            line.split('"')[1]
            for line in macro(self.nsh, "QCONVOY_UNINSTALL_FILES").splitlines()
            if line.strip().startswith("Delete ")
        }
        held = {
            "$INSTDIR\\" + line.split('"')[1]
            for line in macro(self.nsh, "QCONVOY_FIND_HELD FUNC").splitlines()
            if line.strip().startswith("Push ")
        }
        self.assertEqual(len(installed), 4)
        self.assertEqual(deleted, installed)
        self.assertEqual(held, installed)

    def test_owned_name_matches_each_top_level_entry(self):
        self.assertEqual(
            macro(self.nsh, "QCONVOY_OWNED_NAME"),
            "!macro QCONVOY_OWNED_NAME\n  StrCpy $R1 0\n"
            + "".join(
                f'  ${{If}} $R0 == "{n}"\n    StrCpy $R1 1\n  ${{EndIf}}\n'
                for n in ["$$mock.txt", "docs", "qconvoy.exe"]
            )
            + "!macroend\n",
        )

    def test_escape_quotes_dollar_and_double_quote(self):
        self.assertEqual(nsis_files.escape('a$b"c'), 'a$$b$\\"c')


if __name__ == "__main__":
    unittest.main()
