"""Launch a Windows GUI child on an isolated desktop (no foreground window).

The original Java jar starts JavaFX even when driven over the socket protocol.
``CreateProcessW`` with ``STARTUPINFO.lpDesktop`` pointing at a freshly created
desktop keeps the window off the interactive desktop (no focus steal, no flash)
while running the same jar and JVM arguments.
"""
from __future__ import annotations

import itertools
import os
import subprocess
import time

__all__ = ["HiddenDesktopProcess", "launch_hidden_desktop"]

if os.name == "nt":
    import ctypes
    from ctypes import wintypes

    _kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    _user32 = ctypes.WinDLL("user32", use_last_error=True)

    class _STARTUPINFOW(ctypes.Structure):
        _fields_ = [
            ("cb", wintypes.DWORD), ("lpReserved", wintypes.LPWSTR),
            ("lpDesktop", wintypes.LPWSTR), ("lpTitle", wintypes.LPWSTR),
            ("dwX", wintypes.DWORD), ("dwY", wintypes.DWORD),
            ("dwXSize", wintypes.DWORD), ("dwYSize", wintypes.DWORD),
            ("dwXCountChars", wintypes.DWORD), ("dwYCountChars", wintypes.DWORD),
            ("dwFillAttribute", wintypes.DWORD), ("dwFlags", wintypes.DWORD),
            ("wShowWindow", wintypes.WORD), ("cbReserved2", wintypes.WORD),
            ("lpReserved2", ctypes.c_void_p), ("hStdInput", wintypes.HANDLE),
            ("hStdOutput", wintypes.HANDLE), ("hStdError", wintypes.HANDLE),
        ]

    class _PROCESS_INFORMATION(ctypes.Structure):
        _fields_ = [
            ("hProcess", wintypes.HANDLE), ("hThread", wintypes.HANDLE),
            ("dwProcessId", wintypes.DWORD), ("dwThreadId", wintypes.DWORD),
        ]

    class _SECURITY_ATTRIBUTES(ctypes.Structure):
        _fields_ = [
            ("nLength", wintypes.DWORD), ("lpSecurityDescriptor", ctypes.c_void_p),
            ("bInheritHandle", wintypes.BOOL),
        ]

    _kernel32.CreateProcessW.argtypes = [
        wintypes.LPCWSTR, wintypes.LPWSTR, ctypes.c_void_p, ctypes.c_void_p,
        wintypes.BOOL, wintypes.DWORD, ctypes.c_void_p, wintypes.LPCWSTR,
        ctypes.POINTER(_STARTUPINFOW), ctypes.POINTER(_PROCESS_INFORMATION),
    ]
    _kernel32.CreateProcessW.restype = wintypes.BOOL
    _kernel32.CreateFileW.argtypes = [
        wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
        wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE,
    ]
    _kernel32.CreateFileW.restype = wintypes.HANDLE
    _kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    _kernel32.CloseHandle.restype = wintypes.BOOL
    _kernel32.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
    _kernel32.WaitForSingleObject.restype = wintypes.DWORD
    _kernel32.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    _kernel32.GetExitCodeProcess.restype = wintypes.BOOL
    _kernel32.TerminateProcess.argtypes = [wintypes.HANDLE, wintypes.UINT]
    _kernel32.TerminateProcess.restype = wintypes.BOOL
    _user32.CreateDesktopW.argtypes = [
        wintypes.LPCWSTR, wintypes.LPCWSTR, ctypes.c_void_p, wintypes.DWORD,
        wintypes.DWORD, ctypes.c_void_p,
    ]
    _user32.CreateDesktopW.restype = wintypes.HANDLE
    _user32.CloseDesktop.argtypes = [wintypes.HANDLE]
    _user32.CloseDesktop.restype = wintypes.BOOL

    _DESKTOP_ALL_ACCESS = 0x000F01FF
    _CREATE_NO_WINDOW = 0x08000000
    _CREATE_UNICODE_ENVIRONMENT = 0x00000400
    _STARTF_USESTDHANDLES = 0x00000100
    _GENERIC_READ, _GENERIC_WRITE = 0x80000000, 0x40000000
    _FILE_SHARE_RW = 0x00000003
    _CREATE_ALWAYS, _OPEN_EXISTING, _NULL_ATTR = 2, 3, 0x80
    _STILL_ACTIVE = 259
    _WAIT_OBJECT_0, _WAIT_TIMEOUT = 0, 0x00000102

    _COUNTER = itertools.count(1)

    class HiddenDesktopProcess:
        """Popen-like handle for a child on an isolated desktop."""

        def __init__(self, pid: int, hprocess: int, hthread: int, hdesktop: int,
                     desktop_name: str, cmd: list[str]) -> None:
            self.pid = int(pid)
            self._hprocess = hprocess
            self._hthread = hthread
            self._hdesktop = hdesktop
            self.desktop_name = desktop_name
            self.cmd = list(cmd)
            self.returncode: int | None = None
            self._closed = False

        def poll(self) -> int | None:
            """Return exit code when finished, else None."""
            if self.returncode is not None:
                return self.returncode
            code = wintypes.DWORD()
            if _kernel32.GetExitCodeProcess(self._hprocess, ctypes.byref(code)):
                if code.value != _STILL_ACTIVE:
                    self.returncode = int(code.value)
                    return self.returncode
            return None

        def wait(self, timeout: float | None = None) -> int:
            """Wait for exit; raise TimeoutExpired if timeout elapses."""
            ms = 0xFFFFFFFF if timeout is None else max(0, int(timeout * 1000))
            result = _kernel32.WaitForSingleObject(self._hprocess, ms)
            if result == _WAIT_TIMEOUT:
                raise subprocess.TimeoutExpired(self.cmd, timeout or 0.0)
            if result != _WAIT_OBJECT_0:
                raise OSError(ctypes.get_last_error(), "WaitForSingleObject failed")
            code = wintypes.DWORD()
            if not _kernel32.GetExitCodeProcess(self._hprocess, ctypes.byref(code)):
                raise OSError(ctypes.get_last_error(), "GetExitCodeProcess failed")
            self.returncode = int(code.value)
            return self.returncode

        def terminate(self) -> None:
            """Terminate the child process."""
            _kernel32.TerminateProcess(self._hprocess, 1)

        kill = terminate

        def cleanup(self) -> None:
            """Stop if needed, close handles and the temporary desktop."""
            if self._closed:
                return
            self._closed = True
            if self.poll() is None:
                try:
                    self.terminate()
                    self.wait(timeout=5)
                except OSError:
                    pass
            _kernel32.CloseHandle(self._hthread)
            _kernel32.CloseHandle(self._hprocess)
            if self._hdesktop:
                _user32.CloseDesktop(self._hdesktop)

    def _environment_block(env: dict[str, str]) -> ctypes.Array:
        """Build a sorted CREATE_UNICODE_ENVIRONMENT block."""
        items = sorted((str(k), str(v)) for k, v in env.items())
        return ctypes.create_unicode_buffer(
            "\0".join(f"{k}={v}" for k, v in items) + "\0\0")

    def launch_hidden_desktop(command: list[str], *, cwd: str,
                              env: dict[str, str], log_path: str) -> HiddenDesktopProcess:
        """Create an isolated desktop and start ``command`` on it.

        stdout/stderr are redirected to ``log_path``; the child inherits only
        the given environment.  Callers must stop the process via ``taskkill``
        or ``terminate`` and then call ``cleanup`` (ServerProcess does both).
        """
        desktop = f"LiikeSimHidden_{os.getpid()}_{next(_COUNTER)}"
        hdesktop = _user32.CreateDesktopW(desktop, None, None, 0,
                                          _DESKTOP_ALL_ACCESS, None)
        if not hdesktop:
            raise OSError(ctypes.get_last_error(), f"CreateDesktopW({desktop}) failed")
        log_dir = os.path.dirname(os.path.abspath(log_path))
        if log_dir:
            os.makedirs(log_dir, exist_ok=True)
        sa = _SECURITY_ATTRIBUTES(ctypes.sizeof(_SECURITY_ATTRIBUTES), None, True)
        hlog = hnull = None
        try:
            hlog = _kernel32.CreateFileW(
                os.path.abspath(log_path), _GENERIC_WRITE, _FILE_SHARE_RW,
                ctypes.byref(sa), _CREATE_ALWAYS, _NULL_ATTR, None)
            hnull = _kernel32.CreateFileW(
                "NUL", _GENERIC_READ, _FILE_SHARE_RW, ctypes.byref(sa),
                _OPEN_EXISTING, _NULL_ATTR, None)
            if hlog == wintypes.HANDLE(-1).value or hnull == wintypes.HANDLE(-1).value:
                raise OSError(ctypes.get_last_error(), "redirect handle creation failed")
            si = _STARTUPINFOW()
            si.cb = ctypes.sizeof(_STARTUPINFOW)
            si.lpDesktop = desktop
            si.dwFlags = _STARTF_USESTDHANDLES
            si.hStdInput = hnull
            si.hStdOutput = hlog
            si.hStdError = hlog
            pi = _PROCESS_INFORMATION()
            cmdline = ctypes.create_unicode_buffer(subprocess.list2cmdline(command))
            envbuf = _environment_block(env)
            flags = _CREATE_NO_WINDOW | _CREATE_UNICODE_ENVIRONMENT
            if not _kernel32.CreateProcessW(
                command[0], cmdline, None, None, True, flags, envbuf,
                os.path.abspath(cwd), ctypes.byref(si), ctypes.byref(pi),
            ):
                raise OSError(ctypes.get_last_error(), "CreateProcessW failed")
            return HiddenDesktopProcess(
                pi.dwProcessId, pi.hProcess, pi.hThread, hdesktop, desktop, command)
        except BaseException:
            _user32.CloseDesktop(hdesktop)
            raise
        finally:
            for handle in (hlog, hnull):
                if handle not in (None, wintypes.HANDLE(-1).value):
                    _kernel32.CloseHandle(handle)

else:

    class HiddenDesktopProcess:  # pragma: no cover - non-Windows placeholder
        """Placeholder type documenting the Windows-only launcher."""

    def launch_hidden_desktop(command: list[str], *, cwd: str,
                              env: dict[str, str], log_path: str) -> HiddenDesktopProcess:
        """Raise on non-Windows platforms."""
        raise OSError("hidden desktop launch is only supported on Windows")
