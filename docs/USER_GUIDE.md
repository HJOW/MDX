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
- **Windows `.md` 기본 프로그램 등록**: Windows 환경의 설정 창 하단 「Windows 파일 연결 (.md)」에서 관리자 권한 없이 현재 사용자(`.md`) 기본 프로그램으로 등록·해제할 수 있습니다. 이미 다른 앱이 Windows 기본값으로 고정되어 있는 경우 Windows 연결 프로그램/기본 앱 설정 창을 열어 MDX 를 선택할 수 있습니다.

### Linux GUI 필수 런타임 패키지
Linux x86-64 환경에서 GUI 와 인쇄를 사용하려면 시스템에 아래 패키지가 설치되어 있어야 합니다.
- Debian / Ubuntu: `libx11-6`, `libxkbcommon0`, `libwayland-client0`, `libgl1` (또는 `libegl1`), `libfontconfig1`, `cups-client` (`lp` / `lpstat`, 인쇄 시)
- 소스 빌드 시: `libx11-dev libxkbcommon-dev libwayland-dev libgl1-mesa-dev libfontconfig1-dev`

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
