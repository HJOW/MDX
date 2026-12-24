#!/usr/bin/env bash
# ==========================================================================
#  MDX 배포판 생성 스크립트 (Linux)
#
#  사용법:  scripts/dist.sh [linux-x64 | windows-arm64]
#    인자 생략 시 호스트 아키텍처로 자동 선택한다.
#      Linux x86-64 → linux-x64      : dist/mdx-<버전>-linux-x86_64.tar.gz
#      Linux ARM64  → windows-arm64  : dist/mdx-<버전>-windows-arm64.zip (교차 빌드)
#
#  AGENTS.md 세부 기능 12 의 가정:
#    - x86-64 용 배포판은 Windows / Linux x86-64 환경에서만 생성
#    - ARM64 용 Windows 배포판은 Windows(x86-64, ARM64) 또는 Linux(ARM64)에서만 생성
#    Linux ARM64 에서의 의미는 HISTORY.md 결정 사항 D-11 참고 (현재: Windows ARM64 교차 빌드로 해석)
#
#  windows-arm64 교차 빌드 준비물:
#    - cargo-xwin  (cargo install --locked cargo-xwin)
#    - clang, lld  (배포판 패키지 관리자로 설치)
#    - cargo-xwin 은 Microsoft CRT / Windows SDK 를 내려받으며, 사용자는 해당 라이선스에 동의해야 한다.
#
#  linux-x64 빌드 준비물 (GUI 연결 후, D-01 에 따라 달라질 수 있음):
#    - 예) libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev 등
# ==========================================================================
set -euo pipefail

# 저장소 루트로 이동
cd "$(dirname "$0")/.."

# 오류 출력 후 종료
die() {
    echo "[오류] $*" >&2
    exit 1
}

HOST_ARCH="$(uname -m)"
TARGET="${1:-auto}"

# --- 대상 자동 선택 ---
if [ "$TARGET" = "auto" ]; then
    case "$HOST_ARCH" in
        x86_64 | amd64) TARGET="linux-x64" ;;
        aarch64 | arm64) TARGET="windows-arm64" ;;
        *) die "지원하지 않는 호스트 아키텍처: $HOST_ARCH" ;;
    esac
fi

# --- 대상별 설정 ---
case "$TARGET" in
    linux-x64)
        case "$HOST_ARCH" in x86_64 | amd64) ;; *) die "linux-x64 배포판은 Linux x86-64 에서만 생성합니다. (현재: $HOST_ARCH)" ;; esac
        TRIPLE="x86_64-unknown-linux-gnu"
        PLATFORM="linux-x86_64"
        ARCHIVE="tar.gz"
        EXE=""
        APP_LIB="libmdx_app.so"
        AI_LIB="libmdx_ai_agent.so"
        THEMES_LIB="libmdx_example_themes.so"
        BUILD=(cargo build)
        ;;
    windows-arm64)
        case "$HOST_ARCH" in aarch64 | arm64) ;; *) die "Linux 에서의 windows-arm64 배포판은 Linux ARM64 에서만 생성합니다. (현재: $HOST_ARCH)" ;; esac
        command -v cargo-xwin >/dev/null 2>&1 || die "cargo-xwin 이 필요합니다: cargo install --locked cargo-xwin"
        TRIPLE="aarch64-pc-windows-msvc"
        PLATFORM="windows-arm64"
        ARCHIVE="zip"
        EXE=".exe"
        APP_LIB="mdx_app.dll"
        AI_LIB="mdx_ai_agent.dll"
        THEMES_LIB="mdx_example_themes.dll"
        BUILD=(cargo xwin build)
        ;;
    *)
        die "사용법: scripts/dist.sh [linux-x64 | windows-arm64]"
        ;;
esac

command -v cargo >/dev/null 2>&1 || die "cargo 를 찾을 수 없습니다. https://rustup.rs 에서 Rust 를 설치하세요."

# --- 대상 타깃 표준 라이브러리 설치 (rustup 이 있을 때만) ---
if command -v rustup >/dev/null 2>&1; then
    rustup target add "$TRIPLE"
fi

# --- 빌드 (실행 파일 mdx, mdx-mcp + 주 구현 동적 라이브러리 + 번들 플러그인) ---
echo "[빌드] $TRIPLE / profile dist"
"${BUILD[@]}" --profile dist --target "$TRIPLE" -p mdx-launcher -p mdx-app -p mdx-mcp -p mdx-ai-agent -p mdx-example-themes

# --- 버전 읽기: cargo pkgid 출력의 마지막 '#' 또는 '@' 뒤 ---
VERSION="$(cargo pkgid -p mdx-launcher | sed -E 's/.*[#@]//')"
NAME="mdx-${VERSION}-${PLATFORM}"
# CARGO_TARGET_DIR 로 빌드 폴더를 바꾼 환경에서도 산출물을 찾는다
OUT_DIR="${CARGO_TARGET_DIR:-target}/${TRIPLE}/dist"
STAGE="dist/${NAME}"

# --- 배포 폴더 구성 ---
rm -rf "$STAGE" "dist/${NAME}.${ARCHIVE}"
mkdir -p "$STAGE"
# 실행 파일 및 동일 경로 동적 라이브러리 복사
for bin in mdx mdx-mcp; do
    [ -f "${OUT_DIR}/${bin}${EXE}" ] || die "${OUT_DIR}/${bin}${EXE} 를 찾을 수 없습니다."
    cp "${OUT_DIR}/${bin}${EXE}" "$STAGE/"
done
[ -f "${OUT_DIR}/${APP_LIB}" ] || die "${OUT_DIR}/${APP_LIB} 를 찾을 수 없습니다."
cp "${OUT_DIR}/${APP_LIB}" "$STAGE/"
# 문서/라이선스 파일 복사 (있는 것만)
for f in README.md LICENSE LICENSE.txt THIRD_PARTY_NOTICES.md; do
    if [ -f "$f" ]; then cp "$f" "$STAGE/"; fi
done
# 기본 제공 확장 폴더, 안내 문서 및 Linux .desktop 복사
if [ -d extensions ]; then cp -R extensions "$STAGE/extensions"; fi
# 번들 플러그인 라이브러리는 매니페스트와 같은 폴더에 둔다 (폴더를 지우면 해당 기능만 사라짐)
[ -f "${OUT_DIR}/${AI_LIB}" ] || die "${OUT_DIR}/${AI_LIB} 를 찾을 수 없습니다."
cp "${OUT_DIR}/${AI_LIB}" "$STAGE/extensions/ai-agent/"
[ -f "${OUT_DIR}/${THEMES_LIB}" ] || die "${OUT_DIR}/${THEMES_LIB} 를 찾을 수 없습니다."
cp "${OUT_DIR}/${THEMES_LIB}" "$STAGE/extensions/example-themes/"
if [ -d docs ]; then cp -R docs "$STAGE/docs"; fi
if [ "$TARGET" = "linux-x64" ] && [ -f assets/mdx.desktop ]; then cp assets/mdx.desktop "$STAGE/"; fi

# --- 압축 ---
if [ "$ARCHIVE" = "tar.gz" ]; then
    tar -czf "dist/${NAME}.tar.gz" -C dist "$NAME"
elif command -v zip >/dev/null 2>&1; then
    (cd dist && zip -qr "${NAME}.zip" "$NAME")
elif command -v python3 >/dev/null 2>&1; then
    (cd dist && python3 -m zipfile -c "${NAME}.zip" "$NAME")
else
    die "zip 또는 python3 이 필요합니다."
fi

echo "[완료] dist/${NAME}.${ARCHIVE}"
