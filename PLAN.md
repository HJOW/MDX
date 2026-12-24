# MDX 프로젝트 진행 계획 (PLAN)

> **이 문서의 규칙**
> - 완료한 작업은 `[ ]` → `[x]` 로 체크한다. (AGENTS.md 작업 규칙 3)
> - 작업 상세 내용과 인수인계 사항은 `HISTORY.md` 에 적는다. **HISTORY.md 는 새 내용을 항상 문서 앞쪽에 넣는다.**
> - 결정이 필요한 사항은 `HISTORY.md` 최상단 「결정 필요 사항」에서 관리하며, 이 문서에서는 `D-xx` 로 참조한다.
> - ⏸ 표시가 붙은 단계는 해당 결정 사항이 확정되기 전에는 착수하지 않는다.

---

## 1. 목표 요약

| AGENTS.md 세부 기능 | 담당 단계 | 주요 크레이트 |
|---|---|---|
| 1. 텍스트 편집기 기본 기능 (저장/불러오기/단축키/대용량, 제한적 메모리) | Phase 1, 3 | mdx-core, mdx-app |
| 2. 줄 번호(좌측), 파일 정보(우측 하단: 용량·줄 수·캐릭터셋) | Phase 1 | mdx-core(file_info), mdx-app |
| 3. 다른 캐릭터셋으로 다시 열기 / 저장 시 캐릭터셋 지정 | Phase 2 | mdx-core(encoding) |
| 4. 확장자로 언어 탐지, 언어별 문법 강조 (자동 완성 없음, SQL 포함) | Phase 4, 15 | mdx-core(language), mdx-syntax |
| 5. git 기능 (VS Code 벤치마킹, GitHub 로그인 연동 없음) | Phase 8 | mdx-git |
| 6. Windows x86-64/ARM64, Linux GUI x86-64 | 전 단계 + Phase 11, 12 | 전체 |
| 7. 저사양 PC, 메모리 512MB 제한 | 전 단계 (메모리 예산) | mdx-core(memory) |
| 8. 밝은/어두운 테마 | Phase 1 | mdx-core(theme), assets/themes |
| 9. md 문서 모드/텍스트 모드, Mermaid, A4 인쇄(페이지 경계 공백) | Phase 5, 6, 7 | mdx-markdown, mdx-mermaid, mdx-print |
| 10. 로컬 MCP (에디터의 모든 기능 제공) | Phase 9 | mdx-mcp |
| 11. Rust 로 구현 | — | — |
| 12. 배포판 생성 스크립트 (bat, sh) | Phase 11, 12 (골격은 Phase 0 완료) | scripts/ |
| 13. 기타 기능 (양 끝 공백 제거, 비정상 공백 치환, 문서/폴더 전체 검색) | Phase 1, 3 | mdx-core, mdx-app |
| 14. 써드파티 확장 기능 | Phase 10 | mdx-ext-api, mdx-ext-host |
| 추가 1. 주 구현 동적 라이브러리 분리(실행 파일 경량화, 동일 경로) + 로딩 스플래시 | Phase 12 | mdx-launcher, mdx-app, scripts/ |
| 추가 2. 설정 창 별도 OS 창 분리 + 기본 글꼴 설정 기능 | Phase 13 | mdx-core(config), mdx-app(fonts, app) |
| 추가 3. Windows 전용 `.md` 파일 기본 프로그램 등록 기능 | Phase 14 | mdx-app(platform/assoc), mdx-core(command) |
| 추가 4. 문법 강조 프로그래밍 언어 SQL 지원 | Phase 15 | mdx-syntax, mdx-core(language), assets/syntaxes |
| 추가 5. UI 목록 텍스트 정렬, Tab 공백 개수 설정, 비-Markdown 파일 즉시 편집 | Phase 16 | mdx-core(config), mdx-app(settings_ui, editor_widget, app) |
| 추가 6. 탭 줄 전체 폭 확장, 파일 툴바, 설정 창 탭 분리 | Phase 17 | mdx-app(app, settings_ui) |
| 추가 7. 문법 강조 지원 언어의 확장자에 대한 기본 프로그램 등록 (Windows·Linux, OS 가 직접 실행하는 확장자 제외) | Phase 17 | mdx-app(win_assoc, Linux 연결 모듈, settings_ui), mdx-syntax |
| 추가 8. ALT + 드래그 직사각형 선택 및 수직 편집 | Phase 18 | mdx-core(buffer), mdx-app(editor_widget) |
| 추가 9. 프로그램·써드파티 라이선스 고지 메뉴/팝업 | Phase 18 | mdx-app(app, notices), THIRD_PARTY_NOTICES.md |
| 추가 10. 설정 기반 미저장 새 문서 자동 복원(메모 기능) | Phase 18 | mdx-core(config), mdx-app(app, state, recovery) |
| 추가 11. 최초 실행 언어별 기본 고정폭 글꼴 자동 선택 | Phase 18 | mdx-core(config), mdx-app(fonts, app) |
| 추가 12. 파일 탐색기 스크롤바 정렬 및 확장 관리 화면 이동 | Phase 19 | mdx-app(app, state, settings_ui, ext_ui) |
| 추가 13. 파일·폴더 드래그 앤 드롭으로 열기 | Phase 20 | mdx-app(app, state) |
| 추가 14. Rust 네이티브(DLL/SO) 플러그인 개발 방식 | Phase 21 | mdx-ext-api(native, ui, sdk), mdx-ext-host(native_runtime), mdx-app(ext_ui, native_ui) |
| 추가 15. AI Agent 번들 플러그인 (우측 사이드바, 설정 탭, 공급자 관리) | Phase 22 | mdx-ai-agent, extensions/ai-agent, scripts/ |
| 추가 16. 베이지·빨강 추가 테마 (네이티브 플러그인 예제 코드 및 배포판 번들) | Phase 23 | mdx-ext-api(theme, native, sdk), mdx-ext-host, mdx-app, examples/native-themes, extensions/example-themes, scripts/ |

---

## 2. 아키텍처

### 2.1 핵심 설계 원칙

1. **GUI 비의존 코어** — 편집/인코딩/언어/git/인쇄 배치/MCP 변환 로직은 GUI 프레임워크를 모르는 크레이트에 둔다.
   GUI 는 `mdx-app` 한 곳에서만 연결한다. (D-01 이 바뀌어도 코어는 그대로)
2. **커맨드 레지스트리 = 모든 기능의 단일 진입점** — 메뉴, 단축키, 커맨드 팔레트, **MCP 도구**, **확장 기능**이
   모두 `mdx_core::command::CommandRegistry` 에 등록된 커맨드를 호출한다.
   → 기능을 커맨드로 등록하기만 하면 "MCP 로 모든 기능 제공" 요구사항이 자동 충족된다.
3. **메모리 예산 기반 캐시** — 캐시(문법 강조, 이미지, Mermaid, 실행 취소, 대용량 블록 등)는
   `mdx_core::memory::BudgetTracker` 로 사용량을 등록하고 예산 초과 시 LRU 로 비운다. (§2.4 예산표)
4. **화면/인쇄 공용 문서 배치** — Markdown 은 "폭을 입력받아 블록 목록을 만드는" 배치 엔진 하나로 화면 표시와
   A4 인쇄를 모두 처리한다. 페이지 분할은 렌더링 방식과 무관한 `mdx_print::paginate` 가 담당한다.
5. **보이는 것만 처리** — 편집기 그리기, 문법 강조, 줄 탐색은 화면에 보이는 영역 위주로 처리한다. (대용량 대응)
6. **플랫폼 의존 코드 격리** — 인쇄 백엔드, IPC(명명 파이프/Unix 소켓), 프로세스 실행 플래그, Windows 파일 연결 등은
   `#[cfg(...)]` 모듈로 분리한다.
7. **경량 런처 + 주 구현 동적 라이브러리 분리** — 실행 파일(`mdx` / `mdx.exe`)은 GUI·렌더링 의존성을 링크하지 않는 초경량 런처로 구성해 즉시 기동하고, GUI 모드에서는 간단한 네이티브 스플래시 이미지를 먼저 띄운 뒤 동일 경로의 주 구현 동적 라이브러리(`mdx_app.dll` / `libmdx_app.so`)를 런타임 명시적 로딩(`LoadLibraryExW` / `dlopen`)하여 본체 진입점을 호출한다. (D-17)

### 2.2 크레이트 구성과 의존 방향

```
mdx-launcher (실행 파일: mdx) ── 경량 네이티브 스플래시 표시 + 동일 경로 동적 라이브러리 런타임 로드 (무거운 의존성 없음)
   │  (LoadLibraryExW / dlopen, C ABI 진입점 호출)
   ▼
mdx-app (동적 라이브러리: mdx_app.dll / libmdx_app.so + 테스트용 rlib) ── GUI, 앱 상태, 커맨드 구현 연결
 ├─ mdx-core       텍스트 버퍼 · 캐릭터셋 · 줄 수 · 언어 탐지 · 파일 정보 · 커맨드 레지스트리 · 테마 · 메모리 예산
 ├─ mdx-syntax     문법 강조 (→ mdx-core)
 ├─ mdx-markdown   문서/텍스트 모드, Markdown 파싱·배치 (→ mdx-core)
 ├─ mdx-mermaid    Mermaid → SVG
 ├─ mdx-print      A4 페이지 설정 · 페이지 분할 · PDF/프린터 출력
 ├─ mdx-git        git CLI 실행 · 출력 해석 (VS Code 이식)
 ├─ mdx-mcp        커맨드 → MCP 도구 변환 (+ 실행 파일 mdx-mcp: stdio 중계) (→ mdx-core)
 ├─ mdx-ext-api    확장 매니페스트 · 공개 API · 네이티브 플러그인 C ABI/SDK (확장 작성자가 의존하는 안정 API)
 └─ mdx-ext-host   확장 탐색 · 로드 · 기여 적용 · WASM/네이티브 런타임 (→ mdx-ext-api)

mdx-ai-agent (네이티브 플러그인: mdx_ai_agent.dll / libmdx_ai_agent.so) ── AI 공급자 통신 · 대화 · 화면 정의 (→ mdx-ext-api 만)
   ▲  mdx-app 은 이 크레이트를 모른다. `extensions/ai-agent/` 폴더가 있으면 런타임에 로드하고, 없으면 관련 화면이 나타나지 않는다.

mdx-example-themes (네이티브 플러그인 예제: mdx_example_themes.dll / libmdx_example_themes.so) ── 베이지·빨강 테마 제공 및 전환 (→ mdx-ext-api 만)
   ▲  본체 코드에 테마를 내장하지 않고 `examples/native-themes/` 에 예제 코드로 두며, 배포판 `extensions/example-themes/` 에 함께 번들한다.
```

### 2.3 디렉터리 구조

```
MDX/
├─ AGENTS.md / PLAN.md / HISTORY.md / README.md / THIRD_PARTY_NOTICES.md
├─ Cargo.toml              워크스페이스 (공통 의존성 버전, 빌드 프로필 release/dist)
├─ .cargo/config.toml      Windows MSVC 정적 CRT 링크
├─ .gitattributes          *.sh=LF, *.bat=CRLF 강제
├─ crates/                 크레이트 12개 (§2.2, Phase 12 에서 mdx-launcher 분리, Phase 22 에서 mdx-ai-agent 추가)
├─ examples/native-plugin/ 네이티브 플러그인 예제 — 화면·작업 스레드·커맨드 (Rust cdylib, 배포판에는 넣지 않음)
├─ examples/native-themes/ 네이티브 테마 플러그인 예제 — 베이지·빨강 테마 (Rust cdylib, 배포판에 번들됨)
├─ assets/themes/          내장 테마 (light.toml, dark.toml) — mdx-core 에 include_str! 로 포함
├─ assets/syntaxes/        내장 추가 문법 정의 (.sublime-syntax: TypeScript, TOML, Kotlin, Dockerfile, PowerShell, INI, SQL)
├─ assets/i18n/            한국어/영어 UI 문자열 리소스 (ko.toml, en.toml)
├─ extensions/             기본 제공 확장 (예제: example-hello, example-wasm-wordcount, example-themes, 번들: ai-agent) — 배포판에 복사하고 ai-agent, example-themes 에는 빌드한 DLL/SO 를 함께 넣음
├─ scripts/                dist.bat (Windows), dist.sh (Linux), gen_notices.ps1
└─ dist/                   배포판 산출물 (mdx(.exe) + mdx_app.dll/libmdx_app.so + mdx-mcp(.exe) 동일 경로 배치, git 무시)
```

### 2.4 메모리 예산표 (목표 상한 512MB, D-06)

| 항목 | 예산 | 비고 |
|---|---:|---|
| 추적하지 않는 기본 사용량 (UI 프레임워크, GPU 드라이버, 폰트 아틀라스) | 128MB | Phase 1.1 프로토타입에서 실측 후 조정 |
| 전체 로드된 문서 텍스트 합 | 128MB | 32MB 초과 파일은 대용량 모드 (D-05) |
| 대용량 파일 블록 캐시 | 32MB | 256KB 블록 × LRU |
| 문법 강조 캐시 | 32MB | 체크포인트 + 보이는 영역 결과 |
| 문서 모드 배치 + 이미지 캐시 | 64MB | 이미지는 표시 크기로 축소 디코딩 |
| Mermaid 렌더링 캐시 | 32MB | |
| 실행 취소 기록 | 32MB | 초과 시 오래된 기록부터 삭제 |
| 확장 기능 (WASM 메모리 합) | 32MB | |
| 기타 (git 출력, 검색 결과 등) | 32MB | |
| **합계** | **512MB** | `mdx_core::memory::DEFAULT_BUDGETS` 와 일치 |

### 2.5 기술 스택 (추천안 — 괄호 안은 결정 번호)

| 영역 | 추천 | 비고 |
|---|---|---|
| GUI | egui/eframe, 렌더러 glow(OpenGL) 기본 + wgpu(DX12/Vulkan) 대체 (D-01) | 한글 IME 를 Phase 1.1 에서 먼저 검증 |
| 텍스트 버퍼 | 자체 피스 테이블 + 원본 저장소 2종(메모리/블록 캐시) (D-05) | `mdx_core::buffer::TextBuffer` |
| 캐릭터셋 | encoding_rs + chardetng (적용 완료) | UTF-16 인코더는 자체 구현 |
| 문법 강조 | syntect (fancy-regex, 순수 Rust) (D-07) | 스코프 → `TokenKind` 매핑 |
| Markdown | pulldown-cmark + 자체 배치 엔진 (D-02, D-16) | |
| Mermaid | 순수 Rust 렌더러 크레이트 평가 후 채택 → SVG → resvg (D-03) | 후보: merman, mermaid-rs-renderer 등 |
| 인쇄 | 공통 A4 페이지 분할 → PDF(krilla 등) / Windows GDI / Linux CUPS (D-04) | |
| git | 시스템 git CLI 호출 (VS Code 와 동일 방식) (D-08) | |
| MCP | 에디터 로컬 IPC + `mdx-mcp` stdio 중계, 공식 Rust SDK(rmcp)는 중계 쪽에만 (D-09) | |
| 확장 | 선언형(extension.toml) + 코드형(WASM, wasmi) (D-10) + 네이티브(Rust DLL/SO, C ABI + JSON) | 네이티브는 샌드박스가 없으므로 사용자 설치본은 설정에서 승인해야 로드 (21.4) |
| AI 통신 | ureq(동기 HTTP) + TLS: Windows Schannel, Linux rustls | 플러그인 DLL/SO 안에만 포함되어 본체 의존성은 늘지 않음 (22.2) |
| 설정/매니페스트 | TOML (toml 크레이트), 별도 OS 뷰포트 창(`show_viewport_immediate`) + 기본 글꼴 설정 (D-18) | |
| 실행 경량화/스플래시 | 초경량 런처(`mdx`) + 동일 경로 `cdylib`(`mdx_app.dll` / `libmdx_app.so`) 명시적 동적 로드 + 네이티브 스플래시 (D-17) | |
| Windows 파일 연결 | `HKCU\Software\Classes` ProgId/`RegisteredApplications` 등록 + `SHChangeNotify` / 공식 기본 앱 안내 (D-19) | 관리자 권한 불필요 |

---

## 3. 단계별 계획

### Phase 0 — 계획 및 기본 구조 (완료)
- [x] 0.1 AGENTS.md 요구사항 분석, PLAN.md / HISTORY.md 작성 (결정 필요 사항 + 추천안 포함)
- [x] 0.2 Cargo 워크스페이스 및 크레이트 10개 골격 (GUI 비의존), 빌드 프로필(release/dist), 정적 CRT 설정
- [x] 0.3 mdx-core: 캐릭터셋 탐지/디코딩/인코딩, 스트리밍 줄 수, 줄바꿈 탐지, 언어 탐지, 파일 정보, 커맨드 레지스트리, 테마 모델, 메모리 예산
- [x] 0.4 mdx-print: A4 페이지 설정 + 페이지 분할 알고리즘 (경계 공백 자동 삽입, 고아/과부 줄 방지, 제목 붙여 두기)
- [x] 0.5 mdx-git: git CLI 실행기 + `git status -z` 파서/그룹 분류 (VS Code 이식)
- [x] 0.6 mdx-mcp: 커맨드 메타데이터 → MCP 도구 정의 변환
- [x] 0.7 mdx-ext-api / mdx-ext-host: 확장 매니페스트 형식 + 확장 폴더 탐색
- [x] 0.8 배포 스크립트 `scripts/dist.bat`, `scripts/dist.sh`
- [x] 0.9 내장 테마 2종, 예제 확장, 개발용 CLI (`mdx --info`, `mdx --git-status`)
- [x] 0.10 결정 사항 D-01 ~ D-16 확정 (추천안 채택 완료, HISTORY.md 참고)

### Phase 1 — GUI 기반 및 기본 텍스트 편집기 (D-01, D-05, D-06, D-12, D-13 확정)
- [x] 1.1 GUI 프로토타입: 빈 창 + 한글 IME 입력 + 메모리 실측 (D-01 검증, 결과를 HISTORY.md 에 기록)
- [x] 1.2 피스 테이블 버퍼 (메모리 원본) 구현 + 단위 테스트 (`TextBuffer` 트레이트 구현)
- [x] 1.3 편집기 위젯: 보이는 줄만 그리기(가상화), 커서/선택, 스크롤, 마우스 조작
- [x] 1.4 한글 IME: 조합 중 글자 표시, 후보 창 위치 지정
- [x] 1.5 줄 번호 영역 (편집 창 좌측)
- [x] 1.6 상태 표시줄 (우측 하단: 파일 용량, 줄 수, 캐릭터셋 / 줄바꿈, 언어, 커서 위치)
- [x] 1.7 새 파일 / 열기 / 저장 / 다른 이름으로 저장 (원자적 저장: 임시 파일 → 교체)
- [x] 1.8 탭 (여러 파일), 저장 안 된 변경 표시, 닫을 때 저장 확인
- [x] 1.9 기본 단축키 (부록 A) 및 커맨드 팔레트 — 모든 동작은 커맨드로 등록
- [x] 1.10 실행 취소 / 다시 실행 (예산: Undo)
- [x] 1.11 찾기 / 바꾸기 (대소문자, 단어 단위, 정규식), 줄로 이동
- [x] 1.12 밝은/어두운 테마 전환 + 운영체제 설정 따르기
- [x] 1.13 폰트 로딩 (D-12), UI 문자열 리소스 분리 (D-13)
- [x] 1.14 설정 파일 (TOML), 휴대용 모드
- [x] 1.15 외부에서 파일이 바뀌면 감지하여 다시 불러오기 확인
- [x] 1.16 단일 인스턴스 (이미 실행 중이면 기존 창에서 열기) — IPC 는 Phase 9 와 공용
- [x] 1.17 폴더 열기 + 파일 트리 사이드바 (지연 로딩) — git 기능의 기준 폴더
- [x] 1.18 폴더 내 전체 파일 검색 (현재 문서와 무관한 폴더 전체 검색, 대소문자 구분/무시, 정규식 지원)
- [x] 1.19 공백 정리 도구 (양 끝 공백 제거, 비정상 공백 문자를 일반 공백 문자로 치환)

### Phase 2 — 캐릭터셋
- [x] 2.1 탐지/디코딩/인코딩 코어 (Phase 0 에서 완료: BOM, BOM 없는 UTF-16, UTF-8, chardetng)
- [x] 2.2 「다른 캐릭터셋으로 다시 열기」 메뉴 (`selectable_charsets`) — 수정 중이면 경고
- [x] 2.3 「캐릭터셋 지정 저장」 — 표현 불가 문자 위치 안내 후 취소 / '?' 치환 선택
- [x] 2.4 상태 표시줄의 캐릭터셋 클릭 → 위 두 메뉴
- [x] 2.5 디코딩 오류(U+FFFD 치환) 발생 시 알림 표시줄
- [x] 2.6 지역 힌트: 운영체제 로캘/설정으로 `region_hint` 결정 (한국어 → "kr")
- [x] 2.7 줄바꿈 변환 (LF ↔ CRLF)

### Phase 3 — 대용량 파일 (D-05, D-06 확정)
- [x] 3.1 블록 캐시 원본 저장소 (위치 지정 읽기 + LRU, 예산: LargeFileBlocks)
- [x] 3.2 희소 줄 인덱스 + 백그라운드 줄 수 계산 (상태 표시줄 "계산 중" → 결과)
- [x] 3.3 비 UTF-8 대용량 파일: 열 때 임시 UTF-8 파일로 스트리밍 변환
- [x] 3.4 스트리밍 저장 (피스 순회 → 대상 캐릭터셋 인코딩 → 임시 파일 → 교체, Windows 파일 잠금 처리)
- [x] 3.5 대용량 파일 스트리밍 찾기
- [x] 3.6 긴 줄(수 MB 한 줄) 가로 가상화
- [x] 3.7 메모리 회귀 측정: 1GB 파일 열기·스크롤·편집·저장 중 512MB 이하 유지 확인 (측정 도구 포함)

### Phase 4 — 문법 강조 (D-07 확정)
- [x] 4.1 syntect 연결, 스코프 → `TokenKind` 매핑
- [x] 4.2 기본 문법 집합에 없는 언어 정의 추가 (TypeScript, TOML, Kotlin, Dockerfile, PowerShell, INI 등) + 각 정의의 라이선스 확인
- [x] 4.3 체크포인트 기반 증분 강조 (`CHECKPOINT_INTERVAL_LINES`, 편집 지점 이후만 재계산, 보이는 영역 우선)
- [x] 4.4 강조 캐시 예산, 대용량/긴 줄 제한 (`HIGHLIGHT_FULL_FILE_LIMIT_BYTES`, `MAX_HIGHLIGHT_LINE_BYTES`)
- [x] 4.5 언어 수동 지정 (상태 표시줄 클릭)
- [x] 4.6 문법 정의 지연 로딩 (사용하는 언어만 메모리에)

### Phase 5 — Markdown 문서 모드 (D-02, D-16 확정)
- [x] 5.1a 보기 모드 상태 (`ViewMode`, md 파일은 문서 모드로 시작) — Phase 0 에서 완료
- [x] 5.1 우측 상단 「문서 / 텍스트」 탭 UI
- [x] 5.2 pulldown-cmark 파싱 → 블록 모델
- [x] 5.3 배치 엔진: 문단(한글 줄 나눔), 제목, 목록, 인용, 코드 블록(문법 강조), 표, 수평선, 작업 목록, 각주
- [x] 5.4 이미지 (로컬 파일, 축소 디코딩, 예산: DocumentRender)
- [x] 5.5 링크: 외부 → 시스템 브라우저, 상대 경로 .md → 에디터에서 열기, `#앵커` 이동
- [x] 5.6 텍스트 모드 편집 내용 → 문서 모드 전환 시 즉시 재배치
- [x] 5.7 문서 모드: 편집 불가, 텍스트 선택/복사 가능
- [x] 5.8 테마 연동 (밝은/어두운)

### Phase 6 — Mermaid (D-03 확정)
- [x] 6.1a 도표 종류 판별 (`detect_kind`) — Phase 0 에서 완료
- [x] 6.1 렌더러 크레이트 평가 (지원 도표, 정확도, 라이선스, 메모리, 바이너리 크기, ARM64 빌드) → HISTORY 기록
- [x] 6.2 `DiagramRenderer` 구현 + SVG → resvg 래스터화
- [x] 6.3 결과 캐시 (원문 해시·테마·폭 키, 예산: Mermaid)
- [x] 6.4 문법 오류/미지원 도표: 원문 코드 블록 + 오류 메시지 표시
- [x] 6.5 밝은/어두운 테마 색상

### Phase 7 — 인쇄 (A4) (D-04 확정)
- [x] 7.1 A4 페이지 설정 + 페이지 분할 알고리즘 — Phase 0 에서 완료
- [x] 7.2 문서 배치 결과 → `BlockMetrics` 변환 (A4 본문 폭으로 다시 배치)
- [x] 7.3 인쇄 미리보기 (페이지 경계와 자동 삽입 공백 확인)
- [x] 7.4 PDF 내보내기
- [x] 7.5 Windows 인쇄 (인쇄 대화상자 + 페이지 출력)
- [x] 7.6 Linux 인쇄 (CUPS)
- [x] 7.7 인쇄용 색상 (어두운 테마 사용 중이어도 흰 바탕)

### Phase 8 — Git (VS Code 벤치마킹, §4 매핑표, D-08 확정)
- [x] 8.1 git 실행기 + `status -z` 파서 / 그룹 분류 — Phase 0 에서 완료
- [x] 8.2 저장소 탐지 (열린 폴더/파일 기준), `.git` 변경 감시로 상태 자동 갱신 (디바운스)
- [x] 8.3 소스 제어 패널: 병합 충돌 / 스테이징됨 / 변경 사항 / 추적 안 됨 그룹
- [x] 8.4 스테이징 / 스테이징 취소 / 변경 버리기 (파일 단위)
- [x] 8.5 커밋 (메시지 입력, amend, 모두 커밋)
- [x] 8.6 Diff 보기 (나란히 / 인라인)
- [x] 8.7 편집기 여백에 변경 줄 표시 (추가/수정/삭제)
- [x] 8.8 선택 영역/헝크 단위 스테이징·되돌리기
- [x] 8.9 브랜치: 목록 / 체크아웃 / 생성 / 이름 변경 / 삭제, 상태 표시줄 브랜치 표시
- [x] 8.10 원격: fetch / pull / push / 동기화 (사용자의 credential helper 사용, 로그인 UI 없음), 자동 fetch(선택)
- [x] 8.11 스태시: 저장 / 적용 / 꺼내기 / 삭제
- [x] 8.12 병합 충돌 해결 보조 (현재 / 들어오는 / 둘 다 수락)
- [x] 8.13 커밋 기록 / 파일 기록 및 해당 버전과 비교(diff), 그래프(선택)
- [x] 8.14 Blame (줄별 작성자, 선택)
- [x] 8.15 저장소 초기화(init) / 복제(clone, URL 입력만)
- [x] 8.16 git 미설치·구버전 안내 및 기능 비활성화

### Phase 9 — 로컬 MCP (D-09 확정)
- [x] 9.1 커맨드 → MCP 도구 정의 변환 — Phase 0 에서 완료
- [x] 9.2 에디터 로컬 IPC 서버 (Windows 명명 파이프 / Linux Unix 소켓, 사용자 전용 권한) — 단일 인스턴스와 공용
- [x] 9.3 `mdx-mcp` stdio 중계 (initialize, tools/list, tools/call, 알림)
- [x] 9.4 모든 내장 커맨드에 인자 스키마 작성 + MCP 노출 점검표
- [x] 9.5 리소스(열린 문서 내용) 노출 여부 검토
- [x] 9.6 에디터 미실행 시: 자동 실행 또는 헤드리스 모드 (UI 불필요 커맨드만)
- [x] 9.7 파괴적 커맨드 실행 전 에디터 쪽 확인 옵션
- [x] 9.8 MCP 클라이언트 설정 예시 문서

### Phase 10 — 확장 기능 (D-10 확정)
- [x] 10.1 매니페스트 형식 + 확장 폴더 탐색 — Phase 0 에서 완료
- [x] 10.2 선언형 기여 적용: 언어, 문법 정의, 테마, 단축키
- [x] 10.3 코드 확장 런타임 + 호스트 API (커맨드 등록/실행, 문서 읽기/편집, 알림)
- [x] 10.4 확장 메모리/실행 시간 제한 (예산: Extensions)
- [x] 10.5 확장 관리 UI (목록, 사용/사용 안 함)
- [x] 10.6 확장 개발 가이드 + 예제 (선언형/코드형)

### Phase 11 — 배포 및 품질 (D-11, D-14 확정)
- [x] 11.1 `dist.bat` / `dist.sh` 골격 — Windows x64 에서 zip 생성 확인
- [x] 11.2 Windows ARM64 배포판 검증 (x64 PC 교차 빌드 / ARM64 PC 기본 빌드) — `scripts\dist.bat arm64` 로 `dist\mdx-0.1.0-windows-arm64.zip` 생성 검증
- [x] 11.3 Linux x86-64 배포판 검증 (GUI 의존 패키지 목록 정리) — WSL(Ubuntu 22.04)에서 `dist.sh` 로 `tar.gz` 생성, X11(Xvfb) 실행 검증, 의존 패키지 목록을 `docs/USER_GUIDE.md` 에 정리. Wayland 세션·실제 데스크톱 환경·리눅스 한글 IME 는 미확인
- [ ] 11.4 Linux ARM64 → Windows ARM64 교차 빌드 검증 (cargo-xwin) — CI(`.github/workflows/ci.yml`) 및 `scripts/dist.sh` 구성 완료, 실제 Linux ARM64 환경 미보유로 미실행
- [x] 11.5 라이선스 확정(Apache-2.0), LICENSE 및 THIRD_PARTY_NOTICES 자동 생성 (`scripts/gen_notices.ps1` / `cargo metadata`)
- [x] 11.6 실행 파일 아이콘/버전 정보 (Windows 리소스 `crates/mdx-app/build.rs`), Linux .desktop 파일 (`assets/mdx.desktop`)
- [x] 11.7 CI (`.github/workflows/ci.yml`: 빌드·테스트·clippy·메모리 회귀 측정)
- [x] 11.8 사용자 설명서 (`docs/USER_GUIDE.md`, `README.md`)

### Phase 12 — 실행 파일 경량화: 주 구현 동적 라이브러리 분리 및 로딩 스플래시 (D-17 확정)
- [x] 12.0 추가 요구사항 4건 분석 및 `PLAN.md` / `HISTORY.md` 계획·결정 사항(D-17 ~ D-20) 반영
- [x] 12.1 `mdx-app` 본체를 동적 라이브러리(`cdylib` + 테스트용 `rlib`, Windows `mdx_app.dll` / Linux `libmdx_app.so`)로 전환하고 안정적인 `extern "C"` 진입점(명령줄 인자 전달 및 스플래시 종료 콜백 포함) 정의
- [x] 12.2 무거운 외부 의존성을 링크하지 않는 초경량 런처 크레이트 `mdx-launcher` (산출 실행 파일 `mdx` / `mdx.exe`) 신설 및 Windows 아이콘/버전 리소스(`build.rs`) 이관
- [x] 12.3 실행 파일과 동일 경로(`current_exe().parent()`)에서 동적 라이브러리를 명시적으로 로드(`LoadLibraryExW` / `dlopen`)하는 로더 및 파일 누락·심볼 오류 안내 구현
- [x] 12.4 GUI 모드 기동 시 라이브러리 로딩 중 표시되는 경량 네이티브 스플래시 이미지 창 구현 (Windows Win32 GDI 보더리스 창 / Linux X11 보더리스 창, CLI·헤드리스 인자 실행 시 생략, 본체 창 준비 시 자동 닫힘)
- [x] 12.5 배포 스크립트(`scripts/dist.bat`, `scripts/dist.sh`), CI(`.github/workflows/ci.yml`), 단일 인스턴스/MCP 자동 실행 경로 갱신 및 실행 파일(`mdx.exe`) 용량 감소·기동 동작 검증 — Windows x64(`mdx.exe` 306,688 B / `mdx_app.dll` 30,169,600 B) 및 ARM64(`mdx.exe` 300,544 B / `mdx_app.dll` 24,689,664 B) 배포판 생성·실행 검증 완료

### Phase 13 — 별도 설정 창 전환 및 기본 글꼴 설정 (D-18 확정)
- [x] 13.1 설정 UI를 메인 창 내부 패널(`egui::Window`)에서 별도 OS 창(`egui::Context::show_viewport_immediate`, 미지원 환경은 내장 창 폴백)으로 분리하고 닫기/`Esc`/재호출 시 포커스(`ViewportCommand::Focus`) 처리
- [x] 13.2 `mdx_core::config::AppConfig` 에 기본 글꼴 설정 필드(`font_family`) 추가 및 TOML 직렬화·하위 호환 단위 테스트 작성
- [x] 13.3 시스템 폰트 폴더 및 번들/사용자 `fonts/` 폴더에서 글꼴 이름·경로 메타데이터만 경량 스캔(전체 폰트 바이트 비적재로 512MB 메모리 예산 준수)하고, 선택된 글꼴 파일만 온디맨드 로드해 최우선 적용(`fonts.rs`)
- [x] 13.4 별도 설정 창에 기본 글꼴 선택 UI(검색 필터/목록 선택, 「시스템 기본값」 복원, 한글·영문·숫자 미리보기) 구현, 재시작 없는 즉시 반영 및 다국어 리소스(`ko`/`en`) 갱신

### Phase 14 — Windows 전용 `.md` 기본 프로그램 등록 (D-19 확정)
- [x] 14.1 Windows 전용(`#[cfg(windows)]`) 파일 연결 모듈 구현: 관리자 권한 불필요 `HKCU\Software\Classes` 기반 ProgId(`MDX.Markdown`), `.md` `OpenWithProgids`, `RegisteredApplications` / `Capabilities\FileAssociations` 등록·해제 및 등록 상태(실행 파일 경로 일치 여부) 조회
- [x] 14.2 `SHChangeNotify(SHCNE_ASSOCCHANGED, ...)` 로 탐색기 연결 캐시 즉시 갱신 및 Windows 10/11 `UserChoice` 해시 보호 대응 공식 기본 앱 선택 안내(`SHOpenWithDialog` 또는 `ms-settings:defaultapps`) 연동
- [x] 14.3 커맨드 레지스트리(`app.registerMdAssociation`, `app.unregisterMdAssociation`, Windows 전용) 등록 및 별도 설정 창에 Windows 전용 「`.md` 파일 기본 프로그램 등록 / 해제」 섹션 추가 (Linux 빌드에서는 비표시 및 경고 0 확인)
- [x] 14.4 임시 레지스트리 하위 키 격리 기반 등록/해제/경로 갱신 단위 테스트 작성

### Phase 15 — 문법 강조 프로그래밍 언어 SQL 지원 (D-20 확정)
- [x] 15.1 Apache License 2.0 자체 작성 `assets/syntaxes/sql.sublime-syntax` 추가 (표준 ANSI SQL 및 PostgreSQL/MySQL/SQLite/T-SQL/PL/SQL 주요 키워드, 내장 함수, 자료형, 연산자, `--`/`/* */`/`#` 주석, `'...'`/`"..."`/`` `...` ``/`[...]`/`$$...$$` 문자열·식별자, `@`/`:`/`$` 바인드 변수)
- [x] 15.2 `mdx-syntax` 의 `EXTRA_SYNTAXES` 에 `sql` 및 Markdown 코드 블록 별칭(`postgres`, `postgresql`, `mysql`, `mariadb`, `sqlite`, `tsql`, `plsql`) 등록(거대 기본 문법 세트 비초기화 경량 지연 컴파일), `mdx-core::language` 의 SQL 확장자 점검·보강
- [x] 15.3 SQL 문법 강조(복합 쿼리, 다중 줄 주석/문자열 체크포인트 무효화, Markdown 문서 모드 SQL 코드 블록) 단위 테스트 추가 및 문서(`README.md`, `docs/USER_GUIDE.md`) 갱신 — 프로그래밍 언어 선택 창 UI 점검·개선(검색/정렬/현재 언어 표시/확장자 힌트/키보드 조작) 포함

### Phase 16 — UI 목록 정렬, Tab 공백 개수 설정 및 비-Markdown 즉시 편집
- [x] 16.1 프로그래밍 언어 선택 창의 언어 목록 컨트롤과 설정 화면의 글꼴 목록 컨트롤에서 각 선택 항목의 텍스트를 모두 좌측 정렬
- [x] 16.2 설정 화면의 「Tab 입력 시 공백 삽입」 기능에서 Tab 기호 대신 삽입할 공백 개수를 입력받고, 설정 저장·복원 및 실제 Tab 입력 동작에 반영
- [x] 16.3 Markdown(`.md`) 이외의 모든 파일은 열리는 즉시 텍스트 편집 가능하도록 파일 열기 및 편집기 모드 전환 동작 개선 (Markdown 파일의 기존 「문서 / 텍스트」 모드 동작은 유지)

### Phase 17 — 탭 줄 전체 폭, 파일 툴바, 설정 창 탭
- [x] 17.1 열린 파일의 탭 목록 영역(배경·테두리)이 가로 방향 전체를 차지하도록 확장 (개별 탭 크기와 좌측 정렬은 유지, Markdown 「문서 / 텍스트」 전환 버튼의 우측 배치도 유지). 사이드바가 열려 있어도 메뉴·툴바처럼 창 전체 폭(사이드바 위까지)을 차지 (D-21 확정)
- [x] 17.2 상단 메뉴 바로 아래에 가로 전체를 차지하는 툴바 추가: 「새 파일」, 「저장」, 「다른 이름으로 저장」, 「불러오기」 아이콘 버튼 순서로 배치. 높이는 메뉴 줄과 동일. 기존 커맨드(`file.new` / `file.save` / `file.saveAs` / `file.open`)를 재사용하고, 아이콘마다 이름·단축키 툴팁 제공, 밝기/다크 테마 모두에서 식별 가능해야 함
- [x] 17.3 설정 창을 「일반」, 「글꼴」, 「편집기」, 「Git·MCP」, 「기본 프로그램」(Windows·Linux 공통) 5개 탭으로 분리해 각 영역을 해당 탭에만 표시 (설정 항목의 동작·저장 방식은 유지, 기존 `.md` 기본 프로그램 등록 영역은 「기본 프로그램」 탭으로 이동) (D-22 확정)
- [x] 17.4 기본 프로그램 등록 대상 규칙(공통) 및 Windows 파일 연결 모듈(`win_assoc.rs`) 확장: `.md` 전용에서 문법 강조를 지원하는 언어의 확장자로 넓혀 언어 단위 등록·해제·상태 조회 제공
  - 대상: 편집기에서 실제로 강조되는 언어 중 확장자가 있는 언어. 판정은 문법을 컴파일하지 않는 정적 조회로 하고(메모리 제한), 실제 강조 가능 언어와 일치하는지 테스트
  - **OS 가 직접 실행하는 확장자는 목록과 등록에서 제외**: Windows 는 `.bat`, `.cmd`, Linux 는 `.sh`, `.bash`, `.zsh`, `.ksh`. 단 `.js` 는 Windows 에서 직접 실행이 가능하지만 개발자가 자주 쓰는 확장자이므로 예외로 모든 OS 에서 등록 허용 (D-23 확정). 따라서 Windows 에서는 `.sh` 계열, Linux 에서는 `.bat`, `.cmd` 를 등록할 수 있어야 함. 남는 확장자가 없는 언어는 목록에서 숨김 (Windows: Batch, Linux: Shell Script)
  - `.sqlite` 는 보통 데이터베이스 파일이므로 문법 강조는 유지하고 등록에서만 제외 (D-24 확정)
  - 제외 규칙은 OS 를 인자로 받는 한 곳에 두어 두 OS 규칙을 모두 테스트하고, 화면뿐 아니라 등록 함수에서도 거부
  - 기존 연결 보호: 시스템(`HKEY_CLASSES_ROOT`)에 이미 연결이 있는 확장자는 `.ext` 기본값을 쓰지 않고 후보(`OpenWithProgids`·`Capabilities`)로만 등록 (`UserChoice` 는 우회하지 않고 D-19 의 공식 안내 유지). 후보로만 등록된 확장자(예: `.js`)는 「등록 완료」로 처리하지 말고 Windows 에서 기본 앱을 확정해야 함을 안내
  - 언어별 해제는 해당 언어 항목만 제거하고, 공용 키(`Applications\mdx.exe`, `Capabilities`, `RegisteredApplications`)는 남은 언어가 없을 때만 제거. 기존 `.md` 등록(`MDX.Markdown`)과 호환
  - 격리 레지스트리 단위 테스트 추가 (여러 언어 등록, 일부 해제, 기존 연결 보존)
- [x] 17.5 Linux 파일 연결 모듈 추가: 관리자 권한 없이 사용자 영역(XDG)에 언어 단위 등록·해제·상태 조회 제공
  - `.desktop` 항목, `mimeapps.list` 기본 앱 지정, 표준 MIME 유형이 없는 확장자의 유형 정의. 해제 시 MDX 가 추가한 항목만 제거
  - MIME 유형이 제외 대상이나 실행 파일까지 함께 묶는 경우에는 전용 유형을 정의
  - XDG 경로를 인자로 받는 격리 단위 테스트 (Windows 에서도 실행 가능하게 작성). 실제 데스크톱 동작 확인은 Linux 호스트에서 필요 — WSL(Ubuntu 22.04)의 GIO 판정·실행까지 확인, GNOME/KDE 등 실제 데스크톱 환경은 미확인
- [x] 17.6 「기본 프로그램」 탭(Windows·Linux): 프로그래밍 언어 목록에서 언어를 선택한 뒤 「기본 프로그램 등록」 버튼으로 해당 언어의 등록 가능한 모든 확장자 등록
  - 목록은 Markdown 이 최상단, 나머지는 이름순. 항목 텍스트는 좌측 정렬하고 실제 등록될 확장자를 함께 표시
  - 선택한 언어의 등록 상태 표시, 「등록 해제」 유지. 「Windows 기본 앱 설정 열기」는 Windows 에서만 표시
  - `ko`/`en` 다국어 리소스, 두 OS 빌드 경고 0, `README.md`·`docs/USER_GUIDE.md` 갱신

### Phase 18 — 수직 편집, 라이선스 고지, 메모 복원, 최초 실행 글꼴
- [x] 18.0 추가 요구사항 4건의 상세 동작·적용 조건·삭제 조건을 `AGENTS.md` / `PLAN.md` / `HISTORY.md` 에 반영
- [x] 18.1 **수직(세로열) 선택 및 동시 편집**: `Alt` 를 누른 채 마우스를 수직 이동하거나 직사각형 범위로 드래그하면 열 단위 선택 상태로 전환하고, 입력·삭제가 선택된 모든 행에 같은 논리적 열 위치로 적용되도록 구현 (Notepad++ 벤치마킹)
  - 선택 시작·끝 열·행을 명시적으로 보존하고, 탭/유니코드/가변 폭 문자에 대한 바이트·문자·표시 열 변환 기준을 정해 편집 연산을 `mdx-core` 의 텍스트 버퍼 계층에서 처리
  - `Alt` 를 떼거나 일반 커서/선택으로 전환할 때 수직 편집 모드를 종료하고, 선택 범위가 없는 각 행은 건드리지 않음
  - 단축키·마우스 조작, IME 입력, 취소/다시 실행, 짧은 줄·빈 줄·혼합 줄바꿈, 대용량 문서의 보이는 영역 위주 갱신 테스트 추가
  - 구현: `mdx_core::column`(표시 열 계산·블록 편집) + `PieceTable` 실행 취소 묶음, 편집기 `Alt`+드래그·`Alt+Shift`+방향키/클릭, MCP `edit.columnSelect`. 「`Alt` 를 떼면 종료」는 드래그 도중에 한해 적용(선택 후 입력은 `Alt` 를 뗀 상태), 짧은 줄은 입력 시 공백으로 채움(Notepad++ 가상 공간) — 작업자 해석, HISTORY.md 참고
- [x] 18.2 **라이선스 고지 팝업**: 메뉴에서 접근 가능한 모달 창으로 MDX 자체 라이선스(Apache-2.0)와 `THIRD_PARTY_NOTICES.md` 기반 써드파티 구성 요소·원본 라이선스 고지를 표시
  - 빌드 시 포함된 고지와 화면 표시 내용이 어긋나지 않도록 공용 내장 리소스 또는 생성 절차로 연결하고 긴 문서는 스크롤·복사 가능하게 구현
  - `ko`/`en` 메뉴·제목·닫기 문자열과 로컬 MCP/커맨드 레지스트리 진입점, 빌드·라이선스 고지 회귀 테스트 추가
  - 구현: `notices.rs` 에서 저장소의 `LICENSE`·자동 생성 `THIRD_PARTY_NOTICES.md` 를 `include_str!` 로 직접 포함, 「도움말」 메뉴·전체 복사·접힘 섹션 UI, `app.showLicenseNotices` 커맨드/MCP, 한·영 UI 및 원문 포함 회귀 테스트
- [x] 18.3 **메모 기능**: 설정에서 기본 비활성화된 자동 복원 옵션을 추가하고, 켜져 있을 때 내용이 있는 **아직 저장하지 않은 새 문서**를 프로그램 설정 디렉터리 아래 별도 복원 디렉터리에 원자적으로 저장
  - 정상 종료 시 해당 새 문서는 저장 확인 없이 보존하고 다음 실행에서 내용·탭 순서·커서 위치 등 복원에 필요한 최소 메타데이터를 다시 불러옴. 빈 새 파일이나 설정이 꺼진 문서는 만들지 않음
  - 복원본이 있는 탭의 닫기 버튼을 누르면 기존 저장 확인을 표시하고, 사용자가 저장하지 않고 닫기로 확정했을 때만 복원본을 영구 삭제
  - 「다른 이름으로 저장」 또는 최초 일반 저장이 성공하면 해당 복원본을 삭제하고 이후에는 사용자가 저장한 파일만 사용. 저장 실패·권한 오류·부분 쓰기는 명시적으로 알리고 기존 복원본을 유지
  - 이미 파일 경로가 있는 일반 문서와 구분해 무효한 복원본·중복 실행·비정상 메타데이터를 안전하게 처리하고, 설정 디렉터리 권한/이동·휴대용 모드 테스트 포함
  - 구현: `AppConfig.memo_enabled`(기본 false), `<config_dir>/recovery/*.json` 문서별 원자 저장, Windows `MoveFileExW` 교체, 시작 시 버전·ID·캐릭터셋·형식 검증 후 탭 순서/활성 탭/커서/언어/줄바꿈 복원, 명시 저장·닫기 시 삭제, 쓰기 실패 시 종료 중단
- [x] 18.4 **최초 실행 기본 글꼴 자동 선택**: 시스템 언어가 한국어 또는 영어이고 사용자가 아직 글꼴을 설정하지 않은 최초 실행일 때 `D2Coding` → `NanumGothicCoding` → `Consolas` 설치 여부를 순서대로 검사해 첫 번째 항목을 기본 글꼴로 저장
  - 세 글꼴이 모두 없으면 `monospace` 계열 글꼴을 찾고, 그마저 없으면 시스템 기본 글꼴 사용
  - 설치 글꼴 이름·별칭·경로는 기존 `fonts.rs` 의 경량 메타데이터 스캔만 사용해 전체 폰트 바이트 적재를 피하고, 실제 선택 파일은 기존 온디맨드 로딩 경로를 사용
  - 최초 실행 판정과 폰트 목록 우선순위를 순수 함수로 분리해 한국어/영어/기타 언어, 복수 후보 설치, 후보 없음, 기존 사용자 설정 보존 테스트를 추가
  - 구현: `config.toml` 이 없을 때만 `D2Coding` > `NanumGothicCoding` > `Consolas` > 고정폭 후보 > 시스템 기본값을 적용하고 즉시 설정 파일을 저장, Linux `fc-list` 의 `spacing` 메타데이터와 패밀리명 폴백으로 고정폭 판정

### Phase 19 — 사이드바 배치 및 설정 구성 정리
- [x] 19.1 파일 탐색기의 스크롤 영역이 내용 폭에 맞춰 줄어들지 않도록 하여 세로 스크롤바를 사이드바 우측 경계에 고정
- [x] 19.2 좌측 사이드바의 「확장 기능」 탭을 제거하고, 별도 설정 창의 「확장 기능」 탭에서 동일한 목록·활성화·다시 불러오기 기능과 오류를 표시

### Phase 20 — 드래그 앤 드롭으로 열기
- [x] 20.1 파일 관리자에서 프로그램 창 안으로 드롭한 항목을 바로 열기: 파일은 현재 창에 탭만 새로 열고, 폴더는 「폴더 열기」와 같게 동작
  - 여러 파일은 각각 탭으로 열고, 이미 열린 파일은 해당 탭으로 전환. 파일과 폴더를 함께 드롭하면 둘 다 처리
  - 작업 영역은 하나뿐이므로 폴더가 여러 개면 첫 번째만 열고 나머지는 건너뛰었다고 알림 — 작업자 해석, HISTORY.md 참고
  - Windows, Linux X11 지원. Linux Wayland 세션은 winit 0.30 이 파일 드롭을 지원하지 않아 제외

### Phase 21 — Rust 네이티브(DLL/SO) 플러그인
- [x] 21.1 공개 API (`mdx-ext-api`): 매니페스트 `native` 항목(플랫폼별 파일 이름 자동 결정)·커맨드 인자 스키마·화면 기여(`sidebar_views`, `settings_tabs`) 추가, 확장 API 버전 2. 플러그인과 본체 사이의 고정 C ABI(`mdx_plugin_init`, JSON 메시지)와 안전한 Rust SDK(`NativePlugin` 트레이트, `export_native_plugin!`)
  - 본체와 플러그인이 egui 나 Rust ABI 를 공유하지 않으므로 서로 다른 컴파일러 버전으로 빌드해도 동작
- [x] 21.2 네이티브 런타임 (`mdx-ext-host`): DLL/SO 로드, ABI 버전 확인, 패닉 격리, 로드 실패 시 해당 확장만 건너뛰고 오류로 보고
- [x] 21.3 선언형 화면: 플러그인이 위젯 구성을 데이터로 넘기면 본체가 egui 로 그리고 입력 이벤트를 돌려줌. 우측 사이드바(`view.toggleRightSidebar`)와 설정 창 탭에 연결하며, 기여가 없으면 사이드바·탭·버튼을 표시하지 않음
- [x] 21.4 커맨드·MCP 노출은 WASM 확장과 같은 경로 사용, 사용자 폴더의 네이티브 플러그인은 설정에서 승인한 경우에만 로드
- [x] 21.5 예제 플러그인(`examples/native-plugin`)과 개발 가이드(`docs/EXTENSIONS.md`)

### Phase 22 — AI Agent 플러그인 (번들)
- [x] 22.1 공급자 관리: OpenCode, OpenAI API, Claude Platform, Ollama, LM Studio 를 여러 개 등록·수정·삭제하고 목록으로 표시. 이름, API 서버 주소, API 키 입력. API 키는 화면에 다시 표시하지 않고 Windows 는 DPAPI, Linux 는 사용자 전용 권한 파일로 보관
- [x] 22.2 통신: Chat Completions / Responses / Claude Messages 3가지 요청 방식의 스트리밍, 모델 목록 조회, 추론 수준, 중지, 오류 안내
- [x] 22.3 우측 사이드바: 대화 내용, 프롬프트 입력창, 공급자·모델·추론 수준 선택, 요청/중지, 새 대화, 현재 문서 첨부
- [x] 22.4 에이전트 동작: 모델이 도구로 에디터 작업(문서 읽기·수정·저장, 폴더 검색, Git 조회)과 터미널 명령 실행을 수행. 조회는 바로 실행
  - 설정의 「권한」: **수동**(기본값)은 파일 열기·수정·저장, 터미널 명령 등 민감한 작업마다 사이드바에서 승인·거부를 받고 응답할 때까지 대기(승인하면 터미널 명령도 실행), **모두 허용**은 확인 없이 실행
  - 터미널 명령: Windows PowerShell / Linux `sh`, 작업 폴더에서 실행, 시간 제한·출력 크기 제한, 중지 시 하위 프로세스까지 종료
- [x] 22.5 설정 창 「AI Agent」 탭과 MCP 커맨드(질문, 대화 조회, 중지, 새 대화, 공급자 목록)
- [x] 22.6 배포 스크립트(bat, sh)에 번들 추가, `extensions/ai-agent` 폴더를 지워도 나머지 기능이 정상 동작하는지 확인

### Phase 23 — 베이지·빨강 추가 테마 네이티브 플러그인 예제 및 배포판 번들
- [x] 23.1 네이티브 플러그인 테마 기여·전환 API (`mdx-ext-api`, `mdx-core`, `mdx-ext-host`): 고정 C ABI(버전 1) 위에서 플러그인이 Rust 코드로 테마를 정의해 제공하는 `mdx_ext_api::theme` (`ThemeDefinition`), `NativePlugin::themes()`, 호스트 테마 전환 `Host::set_theme` 추가 및 `mdx-ext-host` 런타임 테마 수집·색상 검증
- [x] 23.2 본체 테마 선택·시각 스타일 보강 (`mdx-core::command`, `mdx-app`): `view.setTheme` / `view.listThemes` 내장 커맨드(MCP 노출), 확장 테마 사용 중 `view.toggleTheme` 전환 보정, 상단 `보기 → 테마` 선택 메뉴, `설정 → 확장 기능` 의 실제 기여 테마 개수 반영, 유채색 테마(베이지·빨강) 위젯 색상 연동(`apply_egui_theme`)
- [x] 23.3 베이지·빨강 테마 네이티브 플러그인 예제 구현 (`examples/native-themes`, `extensions/example-themes`): 본체 코드에 내장하지 않고 `examples/native-themes` 예제 크레이트(`mdx_example_themes` DLL/SO)에서 베이지(`beige`, 밝은 테마)와 빨강(`red`, 어두운 크림슨 테마) 2종 및 즉시 적용·목록 커맨드를 구현하고 워크스페이스와 연결
- [x] 23.4 배포판 번들링 및 통합 검증 (`scripts/dist.bat`, `scripts/dist.sh`, 문서): Windows(x64/ARM64)·Linux(x86-64) 배포 스크립트에서 테마 플러그인을 함께 빌드해 `extensions/example-themes/` 에 번들하고, 로드·테마 전환·비활성/폴더 제거 폴백 테스트 및 가이드 문서 갱신

---

## 4. VS Code git 기능 벤치마킹 매핑표

VS Code 저장소 전체 클론은 하지 않고, 필요한 파일을 웹(raw.githubusercontent.com)에서 개별 확인한다.
경로 기준: `https://github.com/microsoft/vscode/tree/main/extensions/git/src/` (MIT 라이선스)
코드를 옮겨 올 때는 파일 머리말에 출처를 적고 `THIRD_PARTY_NOTICES.md` 고지를 유지한다.

| 기능 | VS Code 참고 소스 | MDX 항목 |
|---|---|---|
| git 프로세스 실행, 출력 파싱 (`GitStatusParser` 등) | `git.ts` | 8.1 (완료) |
| 상태 코드 → 리소스 그룹 분류, 저장소 상태 모델 | `repository.ts`, `model.ts` | 8.1 (완료), 8.2, 8.3 |
| 공개 API 타입 (`Status`, `RefType` 등) | `api/git.d.ts` | 8.1 (완료) |
| 커맨드 (stage/unstage/clean/commit/checkout/branch/stash/sync …) | `commands.ts` | 8.4 ~ 8.11 |
| 헝크/선택 영역 스테이징 | `staging.ts` | 8.8 |
| 편집기 여백 변경 표시 | `quickDiffProvider.ts`, `decorationProvider.ts` | 8.7 |
| 상태 표시줄 브랜치·동기화 표시 | `statusbar.ts` | 8.9, 8.10 |
| 자동 fetch | `autofetch.ts` | 8.10 |
| 파일 감시 | `watch.ts` | 8.2 |
| 진행 중 작업 상태 | `operation.ts` | 8.2 ~ 8.11 |
| Blame | `blame.ts` | 8.14 |
| 기록 / 그래프 / 타임라인 | `historyProvider.ts`, `timelineProvider.ts` | 8.13 |
| 복제 | `cloneManager.ts` | 8.15 |
| 인증 (askpass) — **참고만**, 자체 로그인 UI 는 미지원 | `askpass.ts` | 8.10 |
| 브랜치 보호 | `branchProtection.ts` | (선택) |

---

## 5. 위험 요소와 대응

| 위험 | 영향 | 대응 |
|---|---|---|
| GUI 프레임워크의 한글 IME 조합 처리 문제 | 한글 입력 불가/중복 | Phase 1.1 에서 가장 먼저 검증. 편집기 위젯은 IME 이벤트를 직접 처리. 해결 불가 시 D-01 재검토 |
| Windows ARM64 / 원격 데스크톱 / VM 에서 OpenGL 미지원 | 창이 뜨지 않음 | wgpu(DX12) 렌더러로 자동 전환 (D-01) |
| CJK 폰트 크기 (수 MB ~ 수십 MB) | 메모리/배포판 크기 증가 | 시스템 폰트 우선, 필요한 글리프만 아틀라스에 올림 (D-12) |
| Mermaid 순수 Rust 렌더러의 정확도 | 일부 도표 표시 차이 | 평가 후 채택, 미지원 시 원문 표시 (D-03) |
| Linux 인쇄 환경 다양성 | 인쇄 실패 | PDF 내보내기를 항상 제공, CUPS 는 `lp` 명령 사용 (D-04) |
| 대용량 파일을 연 상태에서 외부 프로그램이 파일 변경 | 잘못된 내용 표시 | 블록 읽기 시 크기/수정 시각 확인 → `BufferError::SourceChanged` → 다시 열기 안내 |
| 시스템에 git 미설치 또는 구버전 | git 기능 불가 | 시작 시 버전 확인, 최소 버전 미만이면 안내 후 비활성 (8.16) |
| 배치 파일의 한글/줄바꿈 | 스크립트 오동작 | UTF-8 + `chcp 65001`, `.gitattributes` 로 CRLF 강제 |
| 암시적 동적 링크 시 OS 로더가 `main()` 전에 라이브러리를 먼저 로드함 | 스플래시 이미지가 로딩 완료 후에야 뜸 | 임포트 라이브러리 링크 대신 `LoadLibraryExW` / `dlopen` 명시적 런타임 로딩을 사용해 스플래시 창을 먼저 표시한 뒤 로드 (12.3, 12.4) |
| 시스템 전체 글꼴 바이트를 메모리에 적재할 때의 메모리 급증 | 512MB 상한 초과 위험 | 글꼴 패밀리명/파일 경로만 가볍게 스캔하고 선택된 기본 글꼴 파일 1개만 로드, 나머지는 `SystemFontProvider` 폴백 유지 (13.3) |
| 수직 편집 시 반복 단일 편집으로 인한 실행 취소 폭증·대용량 지연 | 메모리/응답성 저하 | 열 단위 범위를 하나의 편집 트랜잭션으로 묶고 변경 행만 다시 그리거나 강조 재계산하며 실행 취소 예산을 공유 (18.1) |
| 미저장 문서 복원본의 권한 오류·불완전 쓰기·중복 복원 | 사용자 내용 손실 또는 오래된 내용 재표시 | 임시 파일 작성 후 원자적 교체, 복원본별 고유 ID/무결성 메타데이터, 실패 시 명시적 경고와 기존 파일 보존 (18.3) |
| 실행 때마다 최초 실행 글꼴을 자동 적용 | 사용자 지정 글꼴이 덮어써짐 | 최초 실행 여부와 기존 `font_family` 명시 설정을 모두 확인하고 이후 실행에서는 자동 선택을 건너뜀 (18.4) |
| 네이티브 플러그인은 본체와 같은 권한으로 실행됨 (샌드박스 없음) | 악성·결함 플러그인이 본체를 손상 | 사용자 설치본은 승인 후 로드, 패닉 격리, 로드 실패 격리. 격리가 필요한 확장은 WASM 사용을 안내 (21.2, 21.4) |
| AI 모델의 출력은 신뢰할 수 없음 (문서 내용에 숨은 지시 포함) | 의도하지 않은 파일 변경·전송 | 모델이 쓸 수 있는 도구를 고정 목록으로 제한하고, 기본 권한(수동)에서는 파일 변경과 터미널 명령마다 사용자 승인. 승인 화면에는 숨은 문자까지 드러내 표시. 「모두 허용」은 사용자가 명시적으로 고른 경우에만 (22.4) |
| Windows 10/11 의 `.md` `UserChoice` 레지스트리 해시 보호 | 레지스트리 직접 수정만으로 기본 앱 강제 전환 불가 | 표준 `HKCU\Software\Classes` + `RegisteredApplications` 등록 후 `SHOpenWithDialog` / `ms-settings:defaultapps` 공식 절차로 사용자 확정 유도 (14.1, 14.2) |
| 소스 확장자 등록이 기존 실행 연결을 가림 (`.bat`, `.sh`, `.py` 등) | 더블클릭 시 실행 대신 편집기가 열림 | OS 가 직접 실행하는 확장자는 제외하고, 그 밖에는 `HKCU` 만 보지 말고 시스템 연결까지 확인해 연결이 있으면 후보로만 등록 (17.4) |

---

## 부록 A. 기본 단축키 (초안, 설정으로 변경 가능)

| 동작 | 단축키 | 동작 | 단축키 |
|---|---|---|---|
| 새 파일 | Ctrl+N | 찾기 / 바꾸기 | Ctrl+F / Ctrl+H |
| 열기 / 폴더 열기 | Ctrl+O / Ctrl+K Ctrl+O | 줄로 이동 | Ctrl+G |
| 저장 / 다른 이름으로 저장 | Ctrl+S / Ctrl+Shift+S | 커맨드 팔레트 | Ctrl+Shift+P |
| 탭 닫기 | Ctrl+W | 다음 / 이전 탭 | Ctrl+Tab / Ctrl+Shift+Tab |
| 실행 취소 / 다시 실행 | Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z | 문서/텍스트 모드 전환 | Ctrl+Shift+V |
| 잘라내기 / 복사 / 붙여넣기 | Ctrl+X / Ctrl+C / Ctrl+V | 인쇄 | Ctrl+P |
| 모두 선택 | Ctrl+A | 소스 제어 패널 | Ctrl+Shift+G |
| 들여쓰기 / 내어쓰기 | Tab / Shift+Tab | 테마 전환 | (커맨드 팔레트) |
