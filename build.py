#!/usr/bin/env python3
"""Cross-platform interactive build and development menu for Luma."""

import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent
IS_WINDOWS = os.name == "nt"
if IS_WINDOWS:
    for stream in (sys.stdin, sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")


def executable(name):
    candidates = {
        "pnpm": ["pnpm.cmd", "pnpm"] if IS_WINDOWS else ["pnpm"],
        "cargo": ["cargo.exe", "cargo"] if IS_WINDOWS else ["cargo"],
        "wsl": ["wsl.exe", "wsl"] if IS_WINDOWS else ["wsl"],
    }.get(name, [name])
    for candidate in candidates:
        found = shutil.which(candidate)
        if found:
            return found
    print(f"Không tìm thấy lệnh '{name}'. Hãy cài đặt và thêm vào PATH.")
    return None


def wsl_distribution(wsl):
    result = subprocess.run(
        [wsl, "--list", "--quiet"],
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        print("Không đọc được danh sách distro WSL.")
        return None

    output = result.stdout.decode("utf-16le", errors="replace").replace("\x00", "")
    distributions = [
        line.strip().lstrip("*").strip()
        for line in output.splitlines()
        if line.strip().lstrip("*").strip()
    ]
    linux_distributions = [
        name for name in distributions if name.lower() != "docker-desktop"
    ]
    if not linux_distributions:
        print("Không tìm thấy distro Linux phù hợp trong WSL (đã bỏ qua docker-desktop).")
        return None

    preferred = next(
        (name for name in linux_distributions if name.lower() == "ubuntu"),
        linux_distributions[0],
    )
    return preferred


def run(command, cwd=ROOT):
    print("\n> " + subprocess.list2cmdline(command) if IS_WINDOWS else "\n> " + shlex.join(command))
    try:
        return subprocess.run(command, cwd=cwd, check=False).returncode == 0
    except OSError as error:
        print(f"Không thể chạy lệnh: {error}")
        return False


def run_steps(steps):
    for name, command in steps:
        program = executable(command[0])
        if not program:
            return False
        command = [program, *command[1:]]
        print(f"\n--- {name} ---")
        if not run(command):
            print(f"\nLệnh thất bại: {name}")
            return False
    return True


def build_ipk():
    if IS_WINDOWS:
        wsl = executable("wsl")
        if not wsl:
            print("Cần cài WSL và một distro Linux có webOS SDK/WEBOS_NDK.")
            return False

        distro = wsl_distribution(wsl)
        if not distro:
            print("Hãy cài Ubuntu bằng `wsl --install -d Ubuntu`, rồi cài pnpm và webOS SDK.")
            return False

        drive = ROOT.drive.rstrip(":").lower()
        linux_root = f"/mnt/{drive}{ROOT.as_posix()[2:]}"
        script = (
            "set -euo pipefail; "
            f"cd {shlex.quote(linux_root)}; "
            'if ! command -v pnpm >/dev/null 2>&1; then '
            'echo "Lỗi: chưa cài pnpm trong distro Linux."; exit 127; fi; '
            'WINDOWS_MODULES=node_modules; '
            'BACKUP=.build/node_modules-windows-backup; '
            'LINUX_MODULES=.build/node_modules-wsl; '
            'if [ ! -d "$LINUX_MODULES/.pnpm" ]; then '
            'echo "Lỗi: thiếu dependencies Linux tại .build/node_modules-wsl."; exit 2; fi; '
            'if [ -e "$BACKUP" ]; then '
            'echo "Lỗi: thư mục backup dependencies đã tồn tại."; exit 2; fi; '
            'if [ ! -d "$WINDOWS_MODULES" ] || [ -L "$WINDOWS_MODULES" ]; then '
            'echo "Lỗi: trạng thái node_modules Windows không hợp lệ."; exit 2; fi; '
            'mv "$WINDOWS_MODULES" "$BACKUP"; '
            'restore_modules() { '
            'if [ -L "$WINDOWS_MODULES" ]; then rm "$WINDOWS_MODULES"; fi; '
            'if [ -d "$BACKUP" ]; then mv "$BACKUP" "$WINDOWS_MODULES"; fi; }; '
            'trap restore_modules EXIT INT TERM; '
            'ln -s "$LINUX_MODULES" "$WINDOWS_MODULES"; '
            'export PATH="$HOME/.cargo/bin:$PATH"; '
            'if [ -z "${WEBOS_NDK:-}" ] && '
            '[ -x "$HOME/webos-sdk/arm-webos-linux-gnueabi_sdk-buildroot/bin/'
            'arm-webos-linux-gnueabi-gcc" ]; then '
            'export WEBOS_NDK="$HOME/webos-sdk/arm-webos-linux-gnueabi_sdk-buildroot"; fi; '
            'if [ -z "${WEBOS_NDK:-}" ]; then '
            'echo "Lỗi: chưa thiết lập WEBOS_NDK trong Linux."; exit 2; fi; '
            'export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/luma-target}"; '
            'pnpm run package 2>&1 | tee .build/ipk-menu-build.log'
        )
        print(
            f"Đóng gói trong WSL '{distro}' với dependencies Linux riêng; "
            "node_modules Windows sẽ được khôi phục sau build."
        )
        success = run(
            [wsl, "--distribution", distro, "--exec", "bash", "-lc", script]
        )
    else:
        pnpm = executable("pnpm")
        if not pnpm:
            return False
        print("Build IPK; cần có webOS SDK và biến môi trường WEBOS_NDK.")
        success = run([pnpm, "run", "package"])

    if success:
        packages = sorted((ROOT / "dist").glob("*.ipk"))
        print("\nBuild IPK hoàn tất.")
        if packages:
            print("Các file IPK:")
            for package in packages:
                print(f"  {package}")
        else:
            print("Không tìm thấy IPK trong thư mục dist.")
            return False
    return success


def run_preview():
    return run_steps(
        [
            ("Tao assets", ["pnpm", "assets"]),
            (
                "Chay desktop preview tu source hien tai",
                [
                    "cargo",
                    "run",
                    "--locked",
                    "--package",
                    "luma",
                    "--",
                    "--assets",
                    ".build/assets",
                    "--preferences",
                    ".build/preview-home/preferences.json",
                ],
            ),
        ]
    )


def rust_tests():
    return run_steps(
        [
            (
                "Rust workspace tests",
                ["cargo", "test", "--locked", "--workspace", "--all-features"],
            )
        ]
    )


def node_tests():
    return run_steps(
        [
            (label, ["pnpm", script])
            for label, script in [
                ("Release tests", "test:release"),
                ("Home tests", "test:home"),
                ("Icon tests", "test:icons"),
            ]
        ]
    )


def quality_checks():
    return run_steps(
        [
            ("Kiem tra format", ["pnpm", "format:check"]),
            ("Lint va Clippy", ["pnpm", "check"]),
        ]
    )


MENU = {
    "1": ("Đóng gói file IPK", build_ipk),
    "2": ("Chạy desktop preview", run_preview),
    "3": ("Chạy kiểm thử Rust", rust_tests),
    "4": ("Chạy kiểm thử Node.js", node_tests),
    "5": ("Kiểm tra lint và định dạng", quality_checks),
}


def main():
    while True:
        print(
            "\n=== LUMA - MENU XÂY DỰNG ===\n"
            "1. Đóng gói file IPK\n"
            "2. Chạy desktop preview\n"
            "3. Chạy kiểm thử Rust\n"
            "4. Chạy kiểm thử Node.js\n"
            "5. Kiểm tra lint và định dạng\n"
            "0. Thoát"
        )
        try:
            choice = input("Chọn: ").strip()
        except (EOFError, KeyboardInterrupt):
            print()
            return 0
        if choice == "0":
            return 0
        action = MENU.get(choice)
        if action is None:
            print("Lựa chọn không hợp lệ.")
            continue
        print(f"\n=== {action[0]} ===")
        success = action[1]()
        print("\nHoàn tất." if success else "\nTác vụ thất bại; xem thông báo lỗi ở trên.")
        try:
            input("\nNhấn Enter để quay lại menu...")
        except (EOFError, KeyboardInterrupt):
            print()
            return 0


if __name__ == "__main__":
    sys.exit(main())
