# MDX 사용자 설명서

MDX 는 저사양 PC 와 대용량 파일에서도 빠르고 가볍게(메모리 512MB 이내) 동작하는 텍스트 편집기 겸 Markdown 문서 뷰어입니다.

---

## 1. 설치 및 휴대용(Portable) 모드

배포 압축 파일(`mdx-<버전>-<플랫폼>.zip` 또는 `.tar.gz`) 을 원하는 폴더에 풀면 별도 설치 과정 없이 바로 실행할 수 있습니다.
실행 파일(`mdx.exe` / `mdx`) 과 주 구현 동적 라이브러리(`mdx_app.dll` / `libmdx_app.so`) 는 반드시 **같은 폴더**에 위치해야 합니다. GUI 실행 시 라이브러리 로딩 중 간단한 스플래시 이미지가 표시됩니다.

- **일반 모드**:
  - Windows 설정/확장 폴더: `%APPDATA%\MDX\`
  - Linux 설정/확장 폴더: `~/.config/mdx/`
- **휴대용 모드**: `mdx` 실행 파일 옆에 `mdx.portable` 빈 파일을 두면 모든 설정과 사용자 확장을 같은 폴더의 `mdx-data/` 에 저장합니다.
- **설정 창 & 기본 글꼴**: `보기 → 설정` 메뉴를 열면 별도 OS 창으로 설정 UI 가 열립니다. 설치된 시스템 글꼴과 사용자 `fonts/` 폴더 글꼴을 검색해 기본 글꼴로 지정하면 재시작 없이 즉시 반영됩니다.
- **기본 프로그램 등록**: 설정 창의 「기본 프로그램」 탭에서 프로그래밍 언어를 고르고 「기본 프로그램 등록」을 누르면 목록에 표시된 확장자가 모두 MDX 에 연결됩니다. 자세한 내용은 아래 「기본 프로그램 등록」을 참고하세요.

### 기본 프로그램 등록

문법 강조를 지원하는 언어(Markdown 포함)의 소스 파일을 MDX 로 열도록 연결합니다. 관리자 권한은 필요 없으며 현재 사용자에게만 적용됩니다.

- OS 가 직접 실행하는 확장자는 등록할 수 없습니다: Windows 는 `.bat`, `.cmd`, Linux 는 `.sh`, `.bash`, `.zsh`, `.ksh`. `.js` 는 모든 OS 에서 등록할 수 있습니다.
- 등록할 확장자는 목록에 표시됩니다. 언어 단위로 모두 함께 등록·해제됩니다. `.sqlite` 는 보통 데이터베이스 파일이므로 SQL 을 등록해도 연결하지 않습니다.
- **Windows**: 이미 다른 프로그램과 연결된 확장자는 후보로만 등록됩니다. 이때 「등록 완료」가 아니라 확정이 필요하다는 안내가 표시되고 Windows 기본 앱 설정이 열리므로, 해당 확장자의 기본 앱으로 MDX 를 선택해 주세요.
- **Linux**: 다음 사용자 파일만 바꿉니다. 「등록 해제」는 MDX 가 추가한 항목만 되돌립니다.
  - `~/.local/share/applications/mdx-editor.desktop`
  - `~/.config/mimeapps.list`
  - `~/.local/share/mime/packages/mdx-<언어>.xml` (알맞은 표준 파일 유형이 없는 확장자만, `shared-mime-info` 필요)
  - `~/.local/share/mdx/file-associations.json` (등록 기록)
- **Linux**: MDX 폴더 경로에 `%` 가 있으면 데스크톱 환경이 인식하지 못하므로 등록할 수 없습니다.
- MDX 폴더를 옮겼다면 상태에 다른 경로라고 표시됩니다. 다시 등록해 주세요. 폴더를 삭제하기 전에는 먼저 「등록 해제」를 하세요.
- `Makefile`, `Dockerfile` 처럼 확장자가 없는 파일 이름은 등록할 수 없습니다.

### Linux GUI 필수 런타임 패키지
Debian / Ubuntu 기준입니다. 대부분의 데스크톱 설치에는 이미 들어 있지만, 최소 설치에서는 빠진 것이 있을 수 있습니다. 필수 라이브러리가 없으면 창이 뜨지 않고 종료합니다.

| 용도 | 패키지 |
|---|---|
| 창 표시 (X11 / XWayland, 필수) | `libx11-6` `libx11-xcb1` `libxcb1` `libxcursor1` `libxi6` `libxrender1` `libxkbcommon0` `libxkbcommon-x11-0` |
| OpenGL (필수) | `libgl1` 또는 `libegl1`, 드라이버 `libgl1-mesa-dri` |
| Wayland 세션 | `libwayland-client0` `libwayland-cursor0` `libwayland-egl1` `libegl1` |
| 한글 표시 | `fonts-nanum` 또는 `fonts-noto-cjk` |
| 파일 열기·저장 대화상자 | `zenity` 또는 `xdg-desktop-portal` (+ 데스크톱용 백엔드) |
| 인쇄 | `cups-client` (`lp` / `lpstat`) |
| Git 기능 | `git` |
| 기본 프로그램 등록 | `shared-mime-info` |

```sh
sudo apt install libx11-6 libx11-xcb1 libxcb1 libxcursor1 libxi6 libxrender1 libxkbcommon0 libxkbcommon-x11-0 \
    libgl1 libgl1-mesa-dri fonts-nanum zenity
```

- 한글 글꼴이 없으면 메뉴와 문서의 한글이 □ 로 보입니다.
- `zenity` 와 데스크톱 포털이 모두 없으면 파일 열기(`Ctrl+O`)에 아무 반응이 없습니다.
- Wayland 세션에서 창이 뜨지 않으면 `WAYLAND_DISPLAY= ./mdx` 로 XWayland 를 사용해 보세요.
- 배포판은 빌드한 시스템의 glibc 이상에서 실행됩니다. Ubuntu 22.04 에서 빌드하면 glibc 2.35 이상이 필요합니다.
- 소스 빌드에는 Rust 와 C 툴체인(`gcc`, `libc6-dev`)이 필요하고, GUI 개발 패키지는 필요하지 않습니다.

---

## 2. 주요 단축키

| 단축키 | 기능 |
|---|---|
| `Ctrl+N` / `Ctrl+O` / `Ctrl+K Ctrl+O` | 새 파일 / 파일 열기 / 폴더(작업 영역) 열기 |
| `Ctrl+S` / `Ctrl+Shift+S` | 저장 / 다른 이름으로 저장 |
| `Ctrl+W` / `Ctrl+Tab` / `Ctrl+Shift+Tab` | 탭 닫기 / 다음·이전 탭 전환 |
| `Ctrl+Z` / `Ctrl+Y` (`Ctrl+Shift+Z`) | 실행 취소 / 다시 실행 |
| `Ctrl+F` / `Ctrl+H` / `Ctrl+Shift+F` | 문서 내 찾기 / 바꾸기 / 폴더 전체 검색 |
| `Ctrl+G` | 줄 번호로 이동 |
| `Ctrl+B` | 좌측 사이드바(파일/검색/Git/확장) 열기·닫기 |
| `Ctrl+Shift+V` | Markdown **문서 / 텍스트** 모드 전환 |
| `Ctrl+P` | A4 인쇄 미리보기 (PDF 내보내기 및 프린터 인쇄) |
| `Ctrl+Shift+P` / `F1` | 커맨드 팔레트 열기 |
| `Ctrl+Shift+G` | Git 소스 제어 사이드바 열기 |
| `Ctrl+Alt+W` | 예제 WASM 확장(단어 수 세기) 실행 |

---

## 3. 편집기·인코딩·대용량 파일

- **바로 입력**: Markdown 이 아닌 파일과 새 파일은 열거나 탭을 전환하면 클릭하지 않아도 바로 입력할 수 있습니다.
- **대용량 파일 (32MB 초과)**: 자동으로 256KB 블록 LRU 캐시 모드로 열려 1GB 파일도 낮은 메모리(≤ 512MB) 로 스크롤·검색·편집·스트리밍 저장할 수 있습니다.
- **캐릭터셋**: UTF-8, UTF-16 LE/BE, EUC-KR(CP949), Shift_JIS 등 자동 탐지. 상태 표시줄 오른쪽의 인코딩을 클릭해 **다른 캐릭터셋으로 다시 열기** 또는 **지정 캐릭터셋으로 저장** 을 선택할 수 있습니다. (표현 불가능한 문자가 있으면 경고 확인 창 표시)
- **줄바꿈 변환**: 상태 표시줄의 `LF` / `CRLF` 클릭 또는 파일 메뉴로 전환.
- **프로그래밍 언어 선택 & 문법 강조**: 상태 표시줄 오른쪽의 언어 이름 클릭 또는 `보기 → 언어 지정…` 메뉴에서 언어 이름·ID·확장자(예: `sql`, `.ddl`, `rust`)로 검색해 수동 전환할 수 있습니다. **SQL**(표준 ANSI SQL 및 PostgreSQL/MySQL/SQLite/T-SQL/PL/SQL 주요 구문)을 포함해 50여 개 언어와 확장 언어를 지원합니다.
- **텍스트 정리 도구** (`도구` 메뉴): 각 줄 양 끝 공백 제거, 문서 양 끝 공백 제거, 줄 끝 공백 제거, 비정상 공백 문자 치환.

---

## 4. Markdown 문서 모드, Mermaid & A4 인쇄

- `.md` 파일을 열면 기본적으로 **문서 모드**(읽기 전용, 텍스트 선택/복사 가능, 상대 경로/앵커/`http(s)` 링크 지원)로 열립니다. 우측 상단 탭이나 `Ctrl+Shift+V` 로 **텍스트 모드** 와 전환할 수 있습니다.
- 코드 블록 언어 `mermaid` 는 순수 Rust 렌더러로 자동 렌더링되며, 밝은/어두운 테마 색상을 따릅니다.
- `Ctrl+P` **인쇄 미리보기** 에서는 어두운 테마 사용 중에도 항상 **흰 바탕 A4 기준**으로 페이지를 분할해 보여 주며, PDF 내보내기와 OS 프린터 인쇄(Windows 인쇄 대화상자 / Linux CUPS `lp`) 를 지원합니다.

---

## 5. Git 소스 제어 (`Ctrl+Shift+G`)

- 열린 폴더/파일 기준 저장소 자동 탐지 및 `.git` 변경 감시 자동 새로고침.
- **변경 탭**: 병합 충돌 / 스테이징됨 / 변경 사항 / 추적 안 됨 그룹, 커밋(amend / 모두 커밋), Blame, 파일 클릭 시 **나란히 / 인라인 Diff 창**(헝크·선택 줄 단위 스테이징 및 되돌리기 지원).
- **브랜치·스태시 탭**: 브랜치 생성/전환/이름 변경/삭제, Fetch/Pull/Push/Sync (사용자 git credential helper 사용), 스태시 저장/적용/꺼내기/삭제.
- **기록 탭**: 커밋·파일 기록 및 그래프 표시, 특정 커밋 선택 후 **현재 작업 버전과 비교(Diff)** 또는 부모 커밋 대비 변경 확인.
- **병합 충돌**: 충돌 마커가 있는 파일을 열면 상단에 **현재 변경 수락 / 들어오는 변경 수락 / 둘 다 수락** 보조 막대가 나타납니다.

---

## 6. 로컬 MCP & 써드파티 확장 기능

- **로컬 MCP (`mdx-mcp`)**: [docs/MCP_SETUP.md](MCP_SETUP.md) 참고
- **써드파티 확장 개발**: [docs/EXTENSIONS.md](EXTENSIONS.md) 참고

---

## 7. CLI 명령어

```text
mdx [파일 또는 폴더...]           MDX 에디터 GUI 실행
mdx --renderer <glow|wgpu>       렌더러 지정 실행 (기본 glow, 실패 시 wgpu 폴백)
mdx --headless-mcp               GUI 없이 로컬 IPC/MCP 서버만 헤드리스 모드로 실행
mdx --measure-mem [초]           GUI 메모리 실측 후 종료
mdx --bench-large [MB]           대용량 파일(기본 1024MB) 메모리 회귀 측정
mdx --info <파일...>             파일 용량·줄 수·인코딩·줄바꿈·언어 출력
mdx --git-status [폴더]          git 상태 출력
```
