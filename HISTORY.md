# MDX 작업 기록 (HISTORY)

> **작성 규칙 (반드시 지킬 것)**
> 1. **새로 작성하는 내용은 무조건 문서 앞쪽에 넣는다.** 이전 내용은 뒤로 밀어 둔다. (최신 기록이 항상 위)
>    - 새 작업 기록은 「결정 필요 사항」 절 바로 아래, 기존의 가장 최근 기록 **위**에 추가한다.
>    - 기존 기록은 수정하지 않는다. 정정이 필요하면 새 기록에 "정정" 으로 적는다.
> 2. 「결정 필요 사항」 절은 항상 이 작성 규칙 바로 아래(문서 최상단)에 둔다.
>    - 새 결정 사항도 이 절의 **맨 앞**에 추가하고, 반드시 **추천안**을 함께 적는다.
>    - 결정되면 이 절에서 항목을 지우고, 그날 작업 기록에 「확정된 결정」으로 결과를 남긴다.
> 3. 작업 기록 형식: `## YYYY-MM-DD — 제목` → 작업 내용 / 변경 파일 / 검증 / 인수인계 사항
> 4. 작업 후 PLAN.md 의 완료 항목도 `[x]` 로 체크한다.

---

## 결정 필요 사항 (미결)

> 현재 미결 사항 없음 (D-01 ~ D-24 는 모두 확정됨; D-14 는 Apache-2.0 으로 정정됨).

---

## 2026-12-24 — 베이지·빨강 추가 테마 네이티브 플러그인 예제 및 배포판 번들 (Phase 23)

### 작업 내용
1. **네이티브 플러그인 테마 기여 및 전환 API (`mdx-ext-api`, `mdx-core`, `mdx-ext-host`, `23.1`)**:
   - `mdx_ext_api::theme` 모듈(`ThemeDefinition`, `ThemeKind`, `UiColors`, `SyntaxColors`, TOML/JSON 직렬화 보조 함수)을 신설해 네이티브 플러그인이 외부 TOML 파일 없이 Rust 코드로 직접 커스텀 테마를 정의할 수 있도록 했다.
   - 기존 고정 C ABI(`NATIVE_ABI_VERSION = 1`)를 깨지 않고 JSON 메시지(`plugin_methods::THEMES` = `"theme.list"`, `host_methods::EDITOR_SET_THEME` = `"editor.setTheme"`)를 추가했으며, `NativePlugin::themes()` 기본 메서드와 `Host::set_theme()` 를 SDK 에 노출했다. 이전 메시지만 아는 구버전 플러그인은 빈 테마 목록으로 처리해 하위 호환된다.
   - `mdx_core::theme::Theme` 에 선택적 `id: Option<String>` 를 추가하고, `mdx-ext-host` 에서 선언형 테마와 네이티브 플러그인 코드 테마를 `ContributedTheme` 으로 통합 수집·색상 검증하도록 확장했다.
2. **본체 테마 선택·시각 스타일 보강 (`mdx-core::command`, `mdx-app`, `23.2`)**:
   - `view.setTheme` (`"system"`, `"light"`, `"dark"` 또는 확장 테마 고유 ID·이름·표시 이름 지정)과 `view.listThemes` (현재 활성 테마 및 내장·확장 테마 목록 조회) 내장 커맨드를 등록해 메뉴·커맨드 팔레트·로컬 MCP 에서 동일하게 사용할 수 있게 했다.
   - 상단 메뉴바에 `보기 → 테마` 하위 메뉴(내장 3종 + 활성 확장 테마 선택 및 `✓` 표시)를 추가하고, `보기 → 설정 → 일반` 탭의 테마 라벨을 한·영 다국어 리소스(`ko`/`en`)와 연동했다.
   - 확장 커스텀 테마 사용 중 `view.toggleTheme` 을 실행하면 `custom_theme` 을 해제하고 반대 밝기의 내장 테마로 전환되도록 보정했으며, 프레임 도중(설정 창·메뉴·팔레트·확장 재로드 등) `theme_dirty` 가 설정되면 즉시 `apply_egui_theme` 와 `request_repaint` 를 수행하도록 했다.
   - `apply_egui_theme` 에서 비활성·호버·활성·열림 위젯 배경과 테두리 색상까지 테마 팔레트(`tab_inactive_background`, `status_bar_background`, `selection`, `accent`, `border`)를 따르도록 보강해 베이지·빨강 같은 유채색 테마가 편집기·탭·설정 창 전체에 자연스럽게 적용되게 했다.
   - `설정 → 확장 기능` 의 기여 요약에서 매니페스트 정적 배열뿐 아니라 런타임에 네이티브 플러그인이 코드로 등록한 테마 개수도 반영되도록 수정했다.
3. **베이지·빨강 테마 네이티브 플러그인 예제 (`examples/native-themes`, `extensions/example-themes`, `23.3`)**:
   - 테마 색상을 본체 크레이트(`mdx-core` / `mdx-app`)에 하드코딩하지 않고 `examples/native-themes` (`mdx-example-themes`, 산출물 `mdx_example_themes.dll` / `libmdx_example_themes.so`) 예제 크레이트로 분리해 구현했다.
   - **베이지**(`id = "beige"`, `name = "베이지"`, `Light` 계열 — 따뜻한 미색 배경 `#FBF6EC` 과 갈색·청록 문법 강조)와 **빨강**(`id = "red"`, `name = "빨강"`, `Dark` 계열 — 깊이 있는 크림슨·버건디 배경 `#340C12` 과 산호·크림 문법 강조) 2종 테마를 `NativePlugin::themes()` 로 등록하고, 즉시 적용 및 조회 커맨드(`mdx.example-themes.applyBeige`, `applyRed`, `list`)를 함께 제공한다.
   - `Cargo.toml` 의 `members` 와 `default-members` 에 포함해 `cargo build` 만 실행해도 본체와 함께 빌드되고 개발 실행(`target/debug/mdx`) 폴백 경로에서도 자동 로드되도록 연결했다.
4. **배포판 번들링 및 문서화 (`scripts/dist.bat`, `scripts/dist.sh`, 문서, `23.4`)**:
   - `scripts/dist.bat`(Windows x64/ARM64)와 `scripts/dist.sh`(Linux x86-64 / Linux ARM64 → Windows ARM64)에서 `-p mdx-example-themes` 를 함께 빌드해 `extensions/example-themes/` 폴더에 DLL/SO 를 복사하도록 구성했다. 번들 확장이므로 배포판 실행 시 별도 사용자 승인 없이 즉시 테마를 쓸 수 있고, 폴더를 삭제하거나 설정에서 끄면 내장 테마로 안전하게 폴백한다.
   - `README.md`, `docs/EXTENSIONS.md`, `docs/USER_GUIDE.md`, `docs/MCP_SETUP.md` 에 네이티브 테마 플러그인 API 와 번들 예제 안내를 추가했다.

### 변경 파일
- 신규: `crates/mdx-ext-api/src/theme.rs`, `examples/native-themes/{Cargo.toml,extension.toml,src/lib.rs}`, `extensions/example-themes/extension.toml`
- 수정: `Cargo.toml`, `Cargo.lock`, `crates/mdx-core/src/{command.rs,theme.rs}`, `crates/mdx-ext-api/src/{lib.rs,native.rs,sdk.rs}`, `crates/mdx-ext-host/{Cargo.toml,src/{lib.rs,native_runtime.rs}}`, `crates/mdx-app/{Cargo.toml,src/{app.rs,ext_ui.rs,fonts.rs,settings_ui.rs,state.rs}}`, `assets/i18n/{ko.toml,en.toml}`, `scripts/{dist.bat,dist.sh}`
- 문서: `README.md`, `docs/{EXTENSIONS.md,MCP_SETUP.md,USER_GUIDE.md}`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 전체 단위·통합·문서 테스트 통과, 실패 0 (`bundled_native_theme_plugin_registers_beige_and_red_and_falls_back_when_removed`, `converts_and_validates_native_plugin_theme_definitions`, `beige_and_red_themes_have_valid_hex_colors_and_manifests_match`, `all_english_keys_match_korean_keys`, IPC 단독 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --exclude mdx-ai-agent --lib --bins --target x86_64-unknown-linux-gnu -- -D warnings`: Linux 타깃(`mdx-example-themes` 포함) 경고 0.
- `scripts\dist.bat x64` 및 `scripts\dist.bat arm64`: `dist\mdx-0.1.0-windows-x86_64.zip` (`mdx_example_themes.dll` 496,640 B 번들 포함), `dist\mdx-0.1.0-windows-arm64.zip` (`mdx_example_themes.dll` 448,512 B 번들 포함) 생성 확인.
- 배포판 휴대용 종단간 검증: 압축 해제 후 `mdx-mcp.exe --headless` 로 베이지·빨강 테마 전환 및 5개 테마 목록 조회 확인, 빨강 테마 적용 상태에서 `mdx.exe --measure-mem` 정상 기동·종료 확인(`renderer=glow`, `private_mb=108.54`, `working_set_mb=110.66`, 512MB 이내), `extensions/example-themes` 폴더 삭제 시 내장 테마 자동 폴백 및 정상 실행 확인.
- `git diff --check` 및 `dist.bat`(CRLF) / `dist.sh`(LF) 줄바꿈 보존 확인: 오류 없음.

### 확인하지 못한 것
- **Linux 실제 빌드·실행**: 이 PC 의 WSL 디스크 마운트 오류(`ERROR_PATH_NOT_FOUND`)로 WSL 을 기동할 수 없어 `scripts/dist.sh` 실제 실행은 하지 못했고, Linux 타깃(`x86_64-unknown-linux-gnu`) `clippy` 통과와 LF 줄바꿈 보존을 확인했다.

### 인수인계 사항
- `examples/native-themes/extension.toml` 과 `extensions/example-themes/extension.toml` 은 동일한 매니페스트 사본을 유지해야 하며, `examples/native-themes` 의 단위 테스트가 두 파일의 일치를 검증한다.
- 네이티브 플러그인 ABI 버전(`NATIVE_ABI_VERSION = 1`)은 유지되었고 JSON 메시지만 추가되었으므로 기존에 빌드된 네이티브 플러그인과도 호환된다.

---

## 2026-12-21 — AI Agent 번들 플러그인 (Phase 22)

### 작업 내용
1. **플러그인 구성**: `crates/mdx-ai-agent` 를 네이티브 플러그인(`mdx_ai_agent.dll` / `libmdx_ai_agent.so`)으로 만들고 `extensions/ai-agent/` 에 매니페스트를 두었다. 본체(`mdx-app`)는 이 크레이트에 의존하지 않는다(통합 시험용 dev-dependency 만 있음).
2. **공급자 관리** (`provider.rs`, `secret.rs`): OpenCode, OpenAI API, Claude Platform, Ollama, LM Studio 를 여러 개 등록·수정·삭제·연결 확인. 주소 정리(경로 생략·요청 경로 붙여넣기 처리), 이름 중복 검사. API 키는 Windows DPAPI 암호화 / Linux 0600 파일로 저장하고 화면·커맨드에 내보내지 않는다.
3. **통신** (`http.rs`, `sse.rs`, `protocol/`): Chat Completions, Responses, Claude Messages 스트리밍. 모델 목록과 모델별 추론 수준 조회, 일시 오류 재시도, 중지, 오류별 조치 안내. 대화 기록은 공통 형식으로 보관해 대화 도중 공급자·모델을 바꿀 수 있다. 추론 원본(Claude 의 서명된 thinking 블록 등)은 공급자·모델·도구 사용 여부가 같을 때만 되돌려 보낸다.
4. **에이전트** (`agent.rs`, `tools.rs`, `shell.rs`): 도구 13개(탭·문서·선택 영역 읽기, 폴더 검색, 파일 열기, 새 문서, 글자 바꾸기, 저장, Git 조회 3종, 터미널 명령). 모델이 요청한 순서대로 하나씩 실행하고 한 요청에 최대 30번까지 이어 간다.
5. **권한 설정**: 「수동」(기본값)은 민감한 작업마다 우측 사이드바에서 승인·거부를 받고 응답할 때까지 기다린다. 사이드바가 닫혀 있으면 연다. 「모두 허용」은 확인 없이 실행한다. 확인을 기다리는 중에 「모두 허용」으로 바꾸면 그 작업부터 이어서 실행한다.
6. **터미널 명령**: Windows PowerShell / Linux `sh`. 작업 폴더 → 활성 문서의 폴더 → 홈 폴더 순으로 실행 위치를 정한다. 기본 2분·최대 10분 제한, 출력은 앞뒤 30KB 씩 보관, 중지·시간 초과·MDX 종료 시 하위 프로세스까지 끝낸다(Windows 작업 개체 / Linux 프로세스 그룹).
7. **화면**: 우측 사이드바(대화, 프롬프트, 공급자·모델·추론 수준 선택, 요청/중지, 문서 첨부, 에디터 도구)와 설정 창 「AI Agent」 탭. 한국어·영어, 밝은·어두운 테마.
8. **MCP**: `mdx.ai-agent.ask`(파괴적 커맨드로 분류해 MCP 에서 호출하면 확인 대화상자 표시), `conversation`, `stop`, `newConversation`, `providers`.
9. **배포**: `dist.bat`, `dist.sh` 가 플러그인을 빌드해 `extensions/ai-agent/` 에 넣는다. `cargo build` 만 해도 함께 빌드되도록 `default-members` 에 추가했다.

### 함께 고친 것
- **Markdown 문서 모드에서 빈 줄 없이 이어진 목록의 글자가 모두 사라지던 결함**(`mdx-markdown/ast.rs`). 처음부터 있던 문제로, 화면과 인쇄·PDF 에 모두 영향이 있었다.
- `scripts/gen_notices.ps1` 이 cargo 출력을 시스템 문자 집합(CP949)으로 읽어 JSON 오류로 실패하던 문제.

### 작업자 판단 (요구사항 해석 — 다르면 알려 주세요)
- **공식 SDK 대신 공용 HTTP 클라이언트(ureq)를 쓴다.** 공급자 5종이 같은 통신 코드를 쓰고 서버 주소를 사용자가 바꿀 수 있어야 하며, SDK 의 비동기 런타임은 메모리 제한에 부담이 된다.
- **탭 전환, 활성 문서 읽기, 폴더 검색, Git 조회는 「수동」에서도 확인하지 않는다.** 이미 열어 둔 문서와 작업 폴더 안의 내용만 읽는다. 임의의 경로를 여는 「파일 열기」는 확인한다.
- **LM Studio 는 Responses 를 기본 요청 방식으로 쓴다.** 추론 수준 지정이 이 방식에만 문서화되어 있다. 공급자마다 바꿀 수 있다.
- 서버 주소를 다른 서버로 바꾸면 저장된 키를 이어 쓰지 않고 다시 입력받는다.
- 대화 내용은 파일로 저장하지 않는다.

### 변경 파일
- 신규: `crates/mdx-ai-agent/`, `extensions/ai-agent/extension.toml`, `crates/mdx-app/src/ext_ui_ai_tests.rs`
- 수정: `crates/mdx-app/{Cargo.toml,src/{ext_ui.rs,markdown_view.rs,native_ui.rs,state.rs}}`, `crates/mdx-ext-api/src/{native.rs,sdk.rs,ui.rs}`, `crates/mdx-markdown/src/ast.rs`, `Cargo.toml`, `Cargo.lock`, `scripts/{dist.bat,dist.sh,gen_notices.ps1}`, `THIRD_PARTY_NOTICES.md`
- 문서: `docs/{USER_GUIDE.md,MCP_SETUP.md,EXTENSIONS.md}`, `README.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 204개 통과, 실패 0 (간헐적으로 멈추는 기존 IPC 테스트 1개는 따로 실행). 통합 시험은 실제 DLL 과 모의 AI 서버로 등록 → 대화 → 승인 → 문서 수정, 거부, 「모두 허용」, 터미널 실행·중지, 다른 문서로 바뀐 뒤의 승인, 폴더를 지운 상태를 확인한다.
- `cargo clippy --workspace --all-targets -- -D warnings`: Windows·Linux 타깃 모두 경고 0. (Linux 는 C 컴파일러 없이 타입만 검사)
- `scripts\dist.bat x64` 로 만든 배포판을 휴대용으로 실행: 모의 서버와 대화, 문서 수정 승인, PowerShell 명령 승인·실행, 「모두 허용」, 공급자 수정 화면, 밝은·어두운 테마를 화면 캡처로 확인.
- 배포판에서 `extensions/ai-agent` 폴더를 실제로 지우고 실행: AI Agent 버튼·탭·커맨드만 사라지고 나머지는 정상.
- 실제 HTTPS: OpenCode 공개 모델 목록 92개와 모델별 추론 수준 조회 성공.
- 헤드리스(`--headless-mcp`) 대화와 정상 종료, ARM64 용 플러그인 교차 빌드 성공.
- 크기·메모리: `mdx_ai_agent.dll` 1.8MB(x64) / 1.6MB(ARM64), 플러그인 유무에 따른 private 메모리 차이 약 1MB (106.1MB → 107.0MB).

### 확인하지 못한 것
- **실제 AI 응답**: API 키가 필요해 다섯 공급자 모두 실제 대화는 하지 않았다. 요청·응답 형식은 각 공식 문서와 예제 이벤트를 기준으로 시험했다. Ollama·LM Studio 도 이 PC 에 없어 확인하지 못했다.
- **Linux 실제 빌드·실행**: 이 PC 의 WSL 이 자원 부족으로 시작되지 않았다. 플러그인의 TLS 라이브러리(aws-lc)는 C 컴파일러가 필요하며 `gcc`, `libc6-dev` 로 충분할 것으로 예상하지만 확인이 필요하다.
- 사이드바 입력창의 한글 IME 조합은 실제 창에서 확인하지 않았다.

### 발견했지만 고치지 않은 것
- Markdown 문서 모드의 표에서 머리글 줄 아래가 살짝 잘려 보인다(행 높이 계산). 사이드바의 표는 고쳤다. 문서 모드는 표 너비도 함께 바뀌므로 그대로 두었다.
- Claude 의 안전 분류기가 거부했을 때 다른 모델로 자동 전환하는 `fallbacks` 기능은 쓰지 않고 거부되었다고 알린다.

### 인수인계 사항
- 도구를 추가할 때는 `tools.rs` 의 `TOOLS` 와 `plan_action` 을 고치고 민감한 작업인지(`sensitive`) 정한다. 시험 `every_tool_except_reading_is_sensitive` 가 빠뜨린 것을 잡는다.
- 시스템 프롬프트와 도구 목록은 대화 도중 바뀌지 않아야 한다. 바뀌면 프롬프트 캐시와 Claude 의 thinking 블록을 쓸 수 없다.

---

## 2026-12-21 — Rust 네이티브(DLL/SO) 플러그인 방식 추가 (Phase 21)

### 작업 내용
1. **공개 API (`mdx-ext-api`)**
   - 매니페스트에 `native`(라이브러리 이름), `contributes.sidebar_views`, `contributes.settings_tabs`, 커맨드의 `description` / `kind` / `args_schema` 를 추가하고 확장 API 버전을 2로 올렸다. 버전 1 확장은 그대로 동작한다.
   - `native.rs`: 고정 C ABI. 플러그인은 함수 2개(`mdx_plugin_abi_version`, `mdx_plugin_init`)만 내보내고 나머지는 JSON 메시지로 주고받는다. 메모리는 할당한 쪽이 해제한다.
   - `sdk.rs`: `NativePlugin` 트레이트, `Host` / `HostHandle`, `export_native_plugin!`. `unsafe` 없이 플러그인을 만들 수 있고 패닉을 오류로 바꾼다.
   - `ui.rs`: 선언형 화면(`View`, `Widget`, `UiEvent`). 모르는 위젯은 무시해 앞으로 추가해도 호환된다.
2. **런타임 (`mdx-ext-host/native_runtime.rs`)**: Windows `LoadLibraryExW`(플러그인 폴더와 시스템 폴더에서만 의존 DLL 검색) / Linux `dlopen`. ABI 버전 확인, 실패 격리, 확장 예산 예약(파일 크기로 어림), 다시 불러올 때 실행 중인 플러그인 이어 쓰기.
3. **본체 (`mdx-app`)**
   - `native_ui.rs`: 위젯을 egui 로 그린다. Markdown 위젯은 문서 모드의 배치 엔진을 재사용하되, 신뢰할 수 없는 글일 수 있어 이미지는 불러오지 않는다.
   - `ext_ui.rs`: 커맨드 등록(WASM 과 같은 경로 → 메뉴·팔레트·MCP 공용), 플러그인이 예약한 커맨드 실행, 화면 보관(상태가 바뀔 때만 다시 요청).
   - 우측 사이드바와 `view.toggleRightSidebar`(`Ctrl+Alt+B`), 툴바 오른쪽 버튼, 설정 창의 확장 탭. 화면을 제공하는 확장이 없으면 모두 나타나지 않는다.
   - 헤드리스 모드(`--headless-mcp`)에서도 플러그인 요청을 처리한다.
4. **예제와 문서**: `examples/native-plugin`(워크스페이스 구성원, 로더 시험에도 사용), `docs/EXTENSIONS.md` 4장.

### 함께 고친 것
- `edit.findInFiles` 는 검색을 시작만 하고 결과를 돌려주지 않아 MCP 에서 쓸모가 없었다. `edit.getSearchResults` 를 추가했다. `edit.findInFiles` / `git.diff` / `git.log` 에는 화면을 열지 않는 `show: false` 인자를, `edit.getText` 결과에는 `totalLines` 를 추가했다.
- 입력창(찾기, 사이드바 등)에서 `Ctrl+Z` / `Ctrl+Y` 를 누르면 문서까지 함께 되돌아가던 문제를 고쳤다.
- WASM 확장의 범위 교체가 실행 취소 2번으로 기록되던 것을 1번으로 바꿨다.
- 런처가 본체 라이브러리를 내리지 않고 종료한다(플러그인 스레드가 남아 있을 때 종료 중 비정상 종료 방지).

### 작업자 판단 (요구사항 해석 — 다르면 알려 주세요)
- **사용자 폴더의 네이티브 플러그인은 설정에서 체크해야 실행한다.** 샌드박스가 없기 때문이다. 배포판에 포함된 것은 바로 실행한다. 승인 목록은 `config.toml` 의 `approved_native_extensions`.
- **화면은 egui 를 직접 쓰지 않고 데이터로 넘긴다.** egui 를 공유하면 컴파일러와 egui 버전이 정확히 같아야 하고, 어긋나면 원인을 알기 어려운 비정상 종료가 난다.
- **라이브러리는 프로세스가 끝날 때까지 내리지 않는다.** 플러그인이 만든 스레드가 남아 있으면 비정상 종료하기 때문이다. 플러그인 파일을 바꾸려면 MDX 를 다시 실행해야 한다.

### 변경 파일
- 신규: `crates/mdx-ext-api/src/{native.rs,sdk.rs,ui.rs}`, `crates/mdx-ext-host/src/native_runtime.rs`, `crates/mdx-app/src/native_ui.rs`, `examples/native-plugin/`
- 수정: `crates/mdx-ext-api/{Cargo.toml,src/lib.rs}`, `crates/mdx-ext-host/{Cargo.toml,src/lib.rs}`, `crates/mdx-core/src/{command.rs,config.rs}`, `crates/mdx-app/{Cargo.toml,src/{app.rs,ext_ui.rs,git_ui.rs,lib.rs,markdown_view.rs,platform.rs,settings_ui.rs,state.rs}}`, `crates/mdx-launcher/src/main.rs`, `Cargo.toml`, `Cargo.lock`, `assets/i18n/{ko.toml,en.toml}`
- 문서: `docs/{EXTENSIONS.md,USER_GUIDE.md}`, `README.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 172개 통과, 실패 0 (간헐적으로 멈추는 기존 IPC 테스트 1개는 따로 실행). 새 시험은 실제 DLL 을 로드해 화면·커맨드·본체 기능 호출·작업 스레드 갱신·승인 전 미실행·끄기·손상된 파일 격리를 확인한다.
- `cargo clippy --workspace --all-targets -- -D warnings`: Windows 와 Linux 타깃(`x86_64-unknown-linux-gnu`) 모두 경고 0.
- 실제 Windows 창: 격리된 휴대용 사본에 예제 플러그인을 설치해 툴바 버튼과 우측 사이드바 표시, 한글 글꼴·어두운 테마 적용을 화면 캡처로 확인했다. (디버그 빌드 private 110MB)
- AI Agent 작업물을 뺀 별도 사본에서 위 항목을 실행했다.

### 확인하지 못한 것
- **Linux 에서 SO 를 실제로 로드하는 동작**: 이 PC 의 WSL 이 자원 부족으로 시작되지 않아 타깃 clippy 만 확인했다. `cargo test --workspace` 를 Linux 에서 실행하면 같은 시험이 SO 로 동작한다(CI 포함).
- 사이드바 버튼을 실제 마우스로 누르는 동작은 창에서 확인하지 않았다(시험에서는 이벤트를 직접 전달).

### 인수인계 사항
- 다음 작업은 **Phase 22 AI Agent 플러그인**이며 이 체계 위에 만든다.
- ABI 구조체(`HostApi`, `PluginApi`, `AbiStr`, `AbiBuffer`)를 바꾸면 `NATIVE_ABI_VERSION` 을 올린다. 메시지나 위젯을 **추가**하는 것은 올리지 않아도 된다.
- 플러그인이 예약한 커맨드는 확인 없이 실행한다. 동의를 받는 것은 플러그인의 책임이다.
- 네이티브 플러그인 시험은 로드한 DLL 을 지울 수 없어 `target/` 안의 고정된 폴더를 다시 쓴다.

---

## 2026-12-21 — 파일·폴더 드래그 앤 드롭으로 열기 (Phase 20.1)

### 작업 내용
1. 파일 관리자에서 MDX 메인 창 안(위치 무관)으로 드롭한 항목을 바로 연다. 파일은 현재 창에 탭만 새로 열고, 폴더는 「폴더 열기」와 같이 작업 영역과 파일 탐색기를 연다.
2. `AppState::open_dropped_paths` 가 기존 `open_path` / `open_folder` 를 재사용한다. 그래서 이미 열린 파일은 해당 탭으로 전환되고, 수정하지 않은 빈 새 탭 하나만 있으면 그 탭을 대체하며, `.md` 는 문서 모드로 열린다(파일 열기 대화상자와 같음).
3. `MdxApp::handle_dropped_files` 가 매 프레임 egui 의 `raw.dropped_files` 를 읽어 처리하고, 하나라도 열었으면 파일 감시 목록을 갱신하고 창에 포커스를 준다(드롭 직후 바로 입력 가능).
4. 열지 못한 항목은 나머지를 계속 연 뒤 상태 표시줄에 경로와 이유를 알린다. 한국어/영어 문자열 `drop_open_failed`, `drop_folders_skipped` 를 추가했다.

### 작업자 판단 (요구사항 해석 — 다르면 알려 주세요)
- 작업 영역은 하나뿐이므로 **폴더를 여러 개 드롭하면 첫 번째만 열고** 나머지는 건너뛰었다고 알린다.
- 파일과 폴더를 함께 드롭하면 폴더를 먼저 열고 파일을 탭으로 연다.
- 별도 설정 창에 드롭한 것은 무시한다(메인 창만 처리).

### 변경 파일
- 수정: `crates/mdx-app/src/{app.rs,state.rs}`, `assets/i18n/{ko.toml,en.toml}`
- 수정: `README.md`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 간헐적으로 멈추는 기존 IPC 테스트 1개를 뺀 161개 통과, 실패 0 (새 테스트 `dropped_files_open_as_tabs_and_folder_opens_as_workspace` 포함). IPC 테스트는 따로 실행해 통과 확인.
- `cargo clippy --workspace --all-targets -- -D warnings` 와 Linux 타깃(`x86_64-unknown-linux-gnu`) `mdx-app` clippy: 경고 0.
- **실제 Windows 창**: 격리된 휴대용 사본(디버그 빌드)을 띄우고 시험용 스크립트로 다른 프로세스에서 OLE 드롭(`DoDragDrop`, `CF_HDROP`)을 보내 화면을 캡처했다. 파일 2개(한글·공백 이름 포함) → 탭 2개, 폴더 → 파일 탐색기 표시와 탭 유지, 이미 열린 파일 → 해당 탭 전환을 확인했다.
- `git diff --check`: 오류 없음.

### 확인하지 못한 것
- Windows 탐색기에서 손으로 직접 끌어 놓는 동작(위 시험은 스크립트가 드래그 원본 역할을 했다). 드롭 직후 포커스 이동도 시험 중 MDX 가 이미 활성 창이어서 따로 확인하지 못했다.
- Linux X11 실제 동작. winit 0.30.13 소스에 X11 드롭 처리가 있는 것과 Linux 타깃 clippy 통과만 확인했다.

### 인수인계 사항
- **Linux Wayland 세션에서는 동작하지 않는다**: winit 0.30.13 의 Wayland 백엔드에 파일 드롭 구현이 없다. 사용자 설명서에 XWayland 실행 방법을 안내했다. winit 이 지원하면 MDX 코드 변경 없이 동작할 것이다.
- Windows 에서 MDX 를 관리자 권한으로 실행하면 일반 권한 탐색기에서의 드롭을 Windows 가 막는다(UIPI). 프로그램에서 우회하지 않는다.
- MCP 는 기존 `file.open` / `file.openFolder` 의 `path` 인자로 같은 동작을 하므로 커맨드를 추가하지 않았다.
- 이 문서에는 2026-12-14 「Phase 17.4~17.6」 기록부터 최초 기록까지가 뒤쪽에 한 번 더 중복되어 있다. 기존 기록을 수정하지 않는 규칙에 따라 그대로 두었다.

---

## 2026-12-14 — 파일 탐색기 스크롤바 정렬 및 확장 관리 설정 이동 (Phase 19)

### 작업 내용
1. 파일 탐색기 스크롤 영역의 자동 축소를 해제해 세로·가로 스크롤 컨테이너가 사이드바의 사용 가능한 전체 폭과 높이를 사용하도록 수정했다. 이로써 세로 스크롤바가 파일 이름 폭 중간이 아니라 사이드바 우측 경계에 붙는다.
2. 좌측 사이드바에서 「확장 기능」 탭을 제거하고 「파일 탐색기 / 전체 검색 / 소스 제어」 3개 탭만 유지했다.
3. 별도 설정 창에 「확장 기능」 탭을 추가해 기존 목록, 사용/사용 안 함, 다시 불러오기, 메모리 사용량, 사용자 폴더, 로드 오류 표시를 그대로 이동했다.
4. 설정 창에서 확장 상태가 변경되면 그 결과를 메인 앱으로 돌려 주어 기존 커맨드 레지스트리와 선언형/WASM 기여를 즉시 다시 로드하도록 연결했다.
5. 한국어/영어 리소스와 사용자 설명서의 사이드바·확장 위치 안내를 갱신했다.

### 변경 파일
- 수정: `crates/mdx-app/src/{app.rs,state.rs,settings_ui.rs,ext_ui.rs}`
- 수정: `assets/i18n/{ko.toml,en.toml}`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app --lib`: 54개 통과, 실패 0 (`renders_every_settings_tab` 에서 새 「확장 기능」 탭 렌더 포함).
- `cargo test -p mdx-core i18n`: 한국어/영어 리소스 로드 및 키 일치 2개 통과.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo run -p mdx-launcher -- --measure-mem 1.0`: `glow` GUI 정상 기동·종료, private 79.33MB / working set 92.29MB.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 파일 탐색기의 가로·세로 스크롤을 모두 유지하되 스크롤 영역 자체는 사이드바 전체 크기로 고정했다.
- 확장 관리 UI 의 중첩 스크롤을 제거하고 설정 본문의 공용 스크롤 영역을 사용한다. 확장 변경은 기존 `reload_extensions` 경로를 그대로 통과한다.

---

## 2026-12-14 — 최초 실행 기본 글꼴 자동 선택 (Phase 18.4)

### 작업 내용
1. **최초 실행 판정**: 설정 파일(`config.toml`)이 아직 없는 경우에만 자동 글꼴 정책을 실행한다. 결과를 즉시 설정 파일에 저장하므로 이후 실행에서는 시스템 글꼴 목록이나 로캘이 바뀌어도 사용자가 고른 글꼴·「시스템 기본값」 설정을 덮어쓰지 않는다.
2. **우선순위**: 시스템 로캘이 한국어 또는 영어일 때 `D2Coding` → `NanumGothicCoding` → `Consolas` 순서로 설치 후보를 검사한다.
3. **고정폭 폴백**: 세 글꼴이 없으면 고정폭 글꼴을 선택한다. Linux 는 `fc-list %{spacing}` 메타데이터를 사용하고, `fc-list`/Windows 레지스트리/폴더 스캔에서 명시 spacing 을 얻지 못하면 `Mono`, `Code`, `Courier`, `Fixed` 등 패밀리 이름으로 보수 판정한다. 후보가 없으면 `font_family = None` 인 시스템 기본 글꼴을 사용한다.
4. 기존 `discover_available_fonts` 의 파일 이름·경로·페이스 인덱스만 읽는 경량 스캔을 재사용하고, 선택된 글꼴 파일만 `configure_fonts` 에서 한 개 읽어 `Monospace`/`Proportional` 최우선으로 적용한다.
5. 선택 알고리즘을 `choose_initial_font_family` 순수 함수로 분리하고 한국어/영어, 3단계 우선순위, 고정폭 폴백, 후보 없음, 다른 언어, 기존 설정 보존을 단위 테스트했다.
6. `README.md` 와 `docs/USER_GUIDE.md` 에 최초 실행 정책과 이후 사용자 설정 보존을 문서화했다.

### 변경 파일
- 수정: `crates/mdx-app/src/{app.rs,fonts.rs}`, `README.md`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app fonts::tests --lib`: 5개 통과, 실패 0.
- `cargo test -p mdx-app -p mdx-core --lib`: 116개 통과, 실패 0.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- Linux `cargo check -p mdx-app --target x86_64-unknown-linux-gnu`: 통과.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 최초 실행 자동 선택은 설정 파일 부재를 유일한 판정 기준으로 사용한다. 기존 `config.toml` 이 있으면 `font_family` 가 `None` 이어도 사용자가 「시스템 기본값」을 선택한 것으로 보고 재선택하지 않는다.
- 자동 선택은 글꼴 파일 바이트를 모두 읽지 않는다. 전체 시스템 폰트 메타데이터만 경량 스캔하고 실제 선택 파일 1개만 현재 글꼴 적용 과정에서 로드한다.

---

## 2026-12-14 — 미저장 새 문서 메모 복원 (Phase 18.3)

### 작업 내용
1. **기본 비활성 설정**: `AppConfig.memo_enabled` 를 추가했다(기본 `false`, 구버전 설정은 자동으로 비활성). 일반·휴대용 설정 창의 「일반」 탭에서 「미저장 새 문서 메모 복원 사용」으로 명시 활성화하며, 현재 복원 폴더 경로를 표시한다.
2. **종료 시 보존**: 내용이 있고 파일 경로가 없는 새 문서만 `%APPDATA%\MDX\recovery` / `~/.config/mdx/recovery` / `mdx-data/recovery` 아래 문서별 JSON 으로 저장한다. 빈 새 문서와 이미 저장 경로가 있는 파일은 제외하며, 탭 순서·활성 탭·제목·본문·커서/선택·언어·인코딩·줄바꿈을 보존한다.
3. **원자적 쓰기**: 임시 파일을 `sync_all` 한 뒤 교체한다. Windows 는 기존 파일을 먼저 삭제하던 폴백 대신 `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)` 를 사용해 기존 복원본을 유지한 채 교체하며, 임시 파일 이름도 프로세스 내 원자 카운터를 포함해 동시 쓰기 충돌을 막는다.
4. **다음 실행 복원**: 버전 1, 파일 이름/JSON ID, 캐릭터셋, 줄바꿈, 128MB 제한, 중복 ID 를 검증한다. 손상·호환 불가 항목은 사용자 경고로 보고하고 유효한 메모만 탭 순서대로 복원한다.
5. **삭제 조건**: 복원 탭을 「저장 안 함」으로 닫거나 최초 별도 저장에 성공한 뒤 해당 복원본을 삭제한다. 삭제 실패는 오류로 표시하고 탭을 닫지 않는다. 종료 시 복원본 쓰기 실패도 일반 확인으로 우회하지 않고 종료를 중단해 데이터 손실을 막는다.
6. 메모 설정이 활성화된 미저장 새 문서는 창 종료 시 저장 확인을 생략한다. 기존 파일 경로가 있는 수정 문서는 이전처럼 저장 확인을 유지한다.
7. `README.md` 와 `docs/USER_GUIDE.md` 에 설정 위치·복원 대상·삭제 조건·복원 오류 동작을 추가했다.

### 변경 파일
- 신규: `crates/mdx-app/src/recovery.rs`
- 수정: `crates/mdx-core/src/config.rs`, `crates/mdx-app/src/{app.rs,document.rs,lib.rs,settings_ui.rs,state.rs}`, `crates/mdx-app/Cargo.toml`
- 수정: `assets/i18n/{ko.toml,en.toml}`, `README.md`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app -p mdx-core --lib`: 113개 통과, 실패 0 (메모 보존/복원 5개 포함).
- `cargo clippy -p mdx-app -p mdx-core --all-targets -- -D warnings`: 경고 0.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 메모 복원 파일은 앱 실행 중 계속 쓰는 자동 저장이 아니라 정상 종료 시점의 보호본이다. 비정상 종료·프로세스 강제 종료까지 보장하지 않는다.
- 기능을 끄면 이 프로그램이 만든 `recovery/*.json` 파일을 정리하고, 이후 실행에서는 기존 미저장 새 문서에 일반 종료 확인을 적용한다.
- 복원 손상 파일은 임의로 덮어쓰지 않고 다음 정상 종료에서 현재 열린 메모와 일치하지 않는 오래된 `memo-*.json` 정리 대상이 될 수 있다. 사용자 데이터 확인이 필요하면 수동으로 백업해 두어야 한다.

---

## 2026-12-14 — 프로그램·써드파티 라이선스 고지 팝업 (Phase 18.2)

### 작업 내용
1. **내장 고지 모듈 (`notices.rs`)**: 저장소 루트의 `LICENSE` 와 자동 생성 `THIRD_PARTY_NOTICES.md` 를 `include_str!` 로 실행 파일에 직접 포함했다. 화면·배포 파일·자동 생성 결과가 서로 다른 사본으로 갈라지지 않는다.
2. **도움말 팝업**: 「도움말 → 라이선스 및 써드파티 고지…」 메뉴와 닫기 버튼을 추가했다. MDX Apache-2.0 전문은 기본 펼침, 써드파티 고지는 Visual Studio Code/Material Icons/Rust 크레이트 구역별 접힘 헤더와 스크롤 영역으로 표시해 520개 의존성 고지의 배치 부하를 줄였다.
3. **전체 복사**: MDX 라이선스와 써드파티 고지 전체를 한 번에 클립보드로 복사하는 버튼을 제공했다.
4. **커맨드/MCP**: `app.showLicenseNotices` 를 `CommandRegistry` 와 MCP 에 노출해 메뉴·커맨드 팔레트·MCP 가 같은 상태 필드를 사용한다.
5. 한국어·영어 UI 리소스와 `README.md`, `docs/USER_GUIDE.md`, `docs/MCP_SETUP.md` 를 갱신했다.

### 변경 파일
- 신규: `crates/mdx-app/src/notices.rs`
- 수정: `crates/mdx-app/src/{app.rs,lib.rs,state.rs}`, `crates/mdx-core/src/command.rs`
- 수정: `assets/i18n/{ko.toml,en.toml}`, `README.md`, `docs/{USER_GUIDE.md,MCP_SETUP.md}`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app --lib`: 46개 통과, 실패 0 (고지 원문 포함·egui 실제 프레임 렌더·커맨드/MCP 상태 전환 테스트 포함).
- `cargo test -p mdx-core i18n`: 2개 통과, 실패 0 (한국어/영어 키 일치 포함).
- `cargo clippy -p mdx-app -p mdx-core --all-targets -- -D warnings`: 경고 0.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 써드파티 고지는 `scripts/gen_notices.ps1` 로 갱신할 때 빌드에 자동 반영되며, 고지 파일이 바뀌면 원문 포함 회귀 테스트를 다시 실행해야 한다.
- 라이선스 팝업은 큰 고지 전체를 한꺼번에 펼치지 않고 섹션별로 접어 두며, 「전체 복사」는 표시 상태와 관계없이 모든 원문을 복사한다.

---

## 2026-12-14 — 수직(세로열) 선택 및 동시 편집 (Phase 18.1)

### 작업 내용
1. **`mdx_core::column` 신설** (GUI 비의존): 바이트·문자·표시 열 변환 기준, 블록 모델(`ColumnSelection`, 최대 10,000줄), 블록 편집(입력/바꾸기, 지우기, Backspace, Delete, 블록 글자 모으기, 줄 단위 붙여넣기 분배).
   - 표시 열: 일반 1칸, 한글·한자 등 넓은 문자 2칸, 결합 문자 0칸(`unicode-width`), 탭은 `TabExpansion` 으로 지정. 편집기는 `Fixed(4)` 를 쓴다(egui 0.38 이 탭을 위치와 무관하게 공백 4칸으로 그리기 때문에 화면과 맞춤).
   - 블록 경계가 넓은 문자·탭 가운데에 걸치면 가까운 경계(같으면 왼쪽)로 맞추고, 결합 문자는 앞 글자에 붙여 둔다.
   - 줄마다 블록 오른쪽 열 판정에 필요한 앞부분만 읽는다(수 MB 줄 대비).
   - 블록이 걸친 범위가 1MiB 이하이면 범위 전체를 **한 번에 바꾼다**(실행 취소 항목·버퍼 조각이 줄 수와 무관하게 편집당 1개). 더 크면(아주 긴 줄) 줄마다 바꾸고, 조각이 4,096개를 넘으면 편집 범위 조각을 합친다.
2. **`PieceTable` 확장** (`buffer.rs`): 실행 취소 묶음 `with_undo_group`(묶음째 되돌리기/다시 실행, 예산 초과 시 묶음째 버림, 직전 묶음에 이어 붙이기), `replace`(삭제+삽입을 실행 취소 1항목으로), `for_each_line_range`(첫 줄만 찾고 이어서 줄 범위 순회), `compact_range`·`piece_count`(내용·세대·실행 취소 기록을 바꾸지 않는 조각 합치기), `BufferError::InvalidEdit`.
3. **문서 탭 상태** (`document.rs`): `ColumnMode` 와 수직 편집 메서드(`column_insert`/`column_backspace`/`column_delete_forward`/`column_delete`/`column_text`). 수직 선택은 일반 선택(`selection`)을 블록 모서리에 맞춰 두고, 다른 기능(실행 취소, 찾기, MCP 등)이 선택이나 문서를 바꾸면 자동으로 끝난다(맞춰 둔 선택·편집 세대 비교). 이어지는 한 글자 입력은 실행 취소 하나로 묶는다.
4. **편집기** (`editor_widget.rs`):
   - `Alt`+드래그(세로·사각형, 줄 끝 오른쪽 가상 공간 포함), `Alt+Shift+방향키/PageUp/PageDown`(좌우는 문자 경계 단위), `Alt+Shift+클릭`.
   - 입력·IME 확정·붙여넣기·`Tab` 은 블록 모든 줄에, `Backspace`/`Delete` 는 줄마다 한 글자(폭이 있으면 블록 내용), `Shift+Tab` 은 걸친 줄 전체 내어쓰기, 복사·잘라내기는 블록 글자.
   - IME 조합 문자열과 커서를 블록의 모든 줄에 그리고, 블록 배경은 가상 공간까지 이어 그린다. 그리기는 기존처럼 보이는 줄만 한다.
   - `Esc`, 일반 클릭, 방향키·`Home`·`End`·`PageUp`·`PageDown`·`Enter`, `Ctrl+A` 는 수직 선택을 끝낸다. `Ctrl+C`/`Ctrl+S` 등은 끝내지 않는다.
5. **커맨드/MCP**: `edit.columnSelect` 추가(줄 1부터, 표시 열 0부터). `edit.getSelection` 이 수직 선택 범위(`column`)를 함께 돌려주고, 범위 없는 `edit.replaceRange` 는 블록 모든 줄에 적용된다(설명 갱신).
6. 문서: `docs/USER_GUIDE.md`(단축키·사용법), `README.md`, `docs/MCP_SETUP.md`.

### 작업자 판단 (요구사항 해석 — 다르면 알려 주세요)
- **「`Alt` 를 떼면 수직 편집 모드 종료」**: 글자 입력은 `Alt` 를 뗀 상태에서만 가능하므로, 이 조건은 **드래그 도중**에만 적용했다. 드래그 중 `Alt` 를 떼면 일반 선택으로, 드래그 중 `Alt` 를 누르면 수직 선택으로 바뀐다. 마우스를 놓은 뒤에는 `Alt` 를 떼도 블록이 유지되어 입력을 받고, 일반 클릭·커서 이동·`Esc` 로 끝난다.
- **짧은 줄·빈 줄**: Notepad++ 의 직사각형 선택 가상 공간처럼 **입력할 때는 공백으로 채운 뒤 넣는다**. 지우기(Backspace/Delete/잘라내기)는 지울 글자가 없는 줄을 건드리지 않는다. 「선택 범위가 없는 행은 건드리지 않음」은 블록 밖 줄과 지우기에 적용했다.
- 줄 수가 블록과 다른 여러 줄 붙여넣기는 블록 내용을 지우고 블록 왼쪽 위에 그대로 붙여넣은 뒤 수직 선택을 끝낸다(실행 취소 1번).
- `Enter` 는 수직 선택을 끝내고 커서 모서리에서 일반 줄바꿈을 한다.

### 함께 고친 기존 결함
- **일반 마우스 드래그 선택이 누른 지점이 아니라 직전 커서 위치에서 시작**하던 문제. 수정 전 코드로 되돌려 테스트(`plain_drag_starts_at_press_point`)가 실패하는 것을 확인한 뒤 고쳤다. `Shift`+드래그는 기존 선택 시작점에서 넓힌다.

### 변경 파일
- 신규: `crates/mdx-core/src/column.rs`
- 수정: `crates/mdx-core/src/{buffer.rs,command.rs,lib.rs}`, `crates/mdx-core/Cargo.toml`, `Cargo.toml`(`unicode-width` — 이미 egui 쪽에서 쓰던 0.2.3 이라 새 크레이트·고지 없음), `Cargo.lock`
- 수정: `crates/mdx-app/src/{document.rs,editor_widget.rs,state.rs}`
- `README.md`, `docs/{USER_GUIDE.md,MCP_SETUP.md}`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 간헐적으로 멈추는 IPC 테스트 1개(아래 참고)를 뺀 149개 통과, 실패 0. IPC 테스트는 따로 실행해 통과 확인. (새 테스트 34개: core 23개, app 11개 — 마우스 `Alt`+드래그, 드래그 중 `Alt` 전환, `Alt+Shift`+방향키, 입력/Backspace/Delete/Tab/Shift+Tab, IME 조합·확정, 복사/잘라내기/붙여넣기 분배, 짧은 줄·빈 줄 채우기, 혼합 줄바꿈, 실행 취소 묶음·예산, 화면 밖 3,000줄 블록, 10만 줄 문서·20만 바이트 줄, MCP 커맨드).
- `cargo clippy --workspace --all-targets -- -D warnings`: Windows·Linux(`x86_64-unknown-linux-gnu`) 타깃 모두 경고 0.
- 최악 조건 측정(release, 20만 줄 문서의 10,000줄 블록): 입력 1글자 2.3ms, 블록 복사 1.2ms, 30글자 연속 입력 실행 취소 5.2ms, 입력 후 버퍼 조각 3개. (처음 구현한 줄마다 바꾸는 방식은 입력 1글자 215ms·실행 취소가 입력 길이에 비례해 느려져 범위 일괄 교체로 바꿨다.)
- `cargo run -p mdx-launcher -- --measure-mem 0.75`: GUI 정상 기동·종료, `renderer=glow`, `private_mb=71.15`, `working_set_mb=86.05`.
- `git diff --check`: 오류 없음.

### 확인하지 못한 것
- **실제 창에서의 마우스 `Alt`+드래그와 한글 IME 수직 입력**: egui 헤드리스 시험 도구로 입력 이벤트를 넣어 확인했고, 실제 Windows 창에서 손으로는 확인하지 않았다. 특히 Windows 가 `Alt` 키를 메뉴 활성화 등으로 가로채지 않는지 배포판에서 확인 필요.
- Linux 실행(WSL)은 이번에 하지 않았다(타깃 clippy 만 확인). 일부 Linux 데스크톱은 `Alt`+드래그를 창 이동에 써서 편집기까지 오지 않는다(사용 설명서에 `Alt+Shift+방향키` 대안 안내).

### 발견했지만 고치지 않은 것
- `mdx-core` 의 `ipc::tests::ipc_server_and_client_roundtrip` 이 **단독 실행에서도 간헐적으로 멈춘다**(15회 중 2회, 다른 테스트는 10회 모두 통과, `ipc.rs` 는 이번에 바꾸지 않음). `server.stop()` 또는 요청 대기에서 막히는 것으로 추정. CI 가 가끔 시간 초과로 실패할 수 있다.
- 편집기는 탭을 설정의 탭 크기와 무관하게 항상 공백 4칸 폭으로 그린다(egui 기본값, `config.tab_size` 는 Tab 키로 넣는 공백 수에만 쓰임). 수직 선택은 화면 기준(4칸)을 따른다. 렌더러를 탭 정지 방식으로 바꾸면 `document::EDITOR_TABS` 도 함께 바꾼다.
- 8KB 를 넘는 긴 줄을 가로로 스크롤해 가상화 창이 줄 처음이 아닐 때는 그 줄의 블록 배경·커서를 그리지 않는다(편집은 정상).
- 넓은 문자 폭은 `unicode-width` 기준이다. 글꼴이 한글을 정확히 2칸 폭으로 그리지 않으면(대체 글꼴) 블록 테두리가 줄마다 조금 어긋나 보일 수 있다. 편집 위치는 각 줄에 칠해진 범위와 같다.
- 저장소 전체가 rustfmt 기본 설정과 맞지 않아(약 830곳) `cargo fmt` 는 실행하지 않았다.

### 인수인계 사항
- 다음 작업은 **Phase 18.2 라이선스 고지 팝업**이다.
- 수직 선택 상태는 `DocumentTab::column_selection()` 으로만 확인한다(`column_mode` 직접 사용 금지). 새 기능이 `selection` 을 바꾸면 수직 선택은 자동으로 끝나며, 유지하려면 `set_column_selection` 을 쓴다.
- 여러 편집을 한 번에 되돌려야 하는 기능(예: 18.3)은 `PieceTable::with_undo_group` 을 쓸 수 있다.
- 이 PC 의 stable 툴체인이 갱신되어 Linux 타깃 표준 라이브러리가 빠져 있어 `rustup target add x86_64-unknown-linux-gnu` 로 다시 설치했다.

---

## 2026-12-14 — 추가 요구사항 4건 문서·다음 단계 반영 (Phase 18)

### 작업 내용
1. `AGENTS.md` 세부 기능 15~18에 수직 선택/동시 입력, 프로그램·써드파티 라이선스 고지 팝업, 설정 기반 메모 복원, 최초 실행 기본 글꼴 자동 선택 요구사항을 정식 추가했다.
2. `PLAN.md` 목표 요약과 Phase 18 체크리스트에 상세 구현 범위를 등록했다. Phase 18.0(요구사항 문서 반영)만 완료 처리하고 18.1~18.4는 다음 구현 작업으로 남겼다.
3. **수직 편집**은 `Alt` 를 누른 직사각형/세로 드래그 선택 뒤 입력·삭제를 선택된 모든 행에 적용하며, IME·유니코드·탭·혼합 줄바꿈·실행 취소를 하나의 트랜잭션으로 검증하도록 범위를 정했다.
4. **라이선스 팝업**은 메뉴 접근, MDX Apache-2.0 본문과 `THIRD_PARTY_NOTICES.md` 기반 고지, 긴 문서 스크롤/복사, 커맨드·MCP 진입점까지 포함했다.
5. **메모 기능**은 기본 비활성, 내용이 있는 미저장 새 문서만 정상 종료 시 설정 디렉터리 아래 별도 복원본으로 원자 저장하고 다음 실행에서 묻지 않고 복원한다. 복원본의 닫기 확인 후 버리기 또는 파일 저장 성공 시에만 삭제하며, 실패 시 기존 복원본을 유지한다.
6. **최초 실행 글꼴**은 시스템 언어가 한국어/영어이고 기존 사용자 설정이 없을 때 `D2Coding` > `NanumGothicCoding` > `Consolas` > `monospace` > 시스템 기본 글꼴 순서로 결정한다. 이후 실행에서 사용자 글꼴 설정은 덮어쓰지 않는다.

### 변경 파일
- `AGENTS.md`, `PLAN.md`, `HISTORY.md`

### 검증
- 변경 문서의 번호·Phase·체크리스트 연결, 메모 복원본 생성/삭제 조건, 글꼴 우선순위를 상호 대조했다.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 다음 구현 작업은 **Phase 18.1 수직 편집**부터 시작할 수 있으며, 사용자가 명시한 Notepad++ / Windows 11 메모장 동작은 참고 기준으로만 사용한다.
- Phase 18.3 은 이미 저장 경로가 있는 일반 문서가 아니라 **아직 저장하지 않은 새 문서**에만 적용한다.
- Phase 18.4 는 현재 실행마다 글꼴을 다시 고르는 기능이 아니라 최초 실행 또는 명시적인 글꼴 설정 복원 시 1회 적용하는 초기값 정책이다.

---

## 2026-12-14 — Linux x86-64 배포판 검증 (Phase 11.3), `.sqlite` 등록 제외 (D-24)

### 확정된 결정
- **D-24 (B안)**: `.sqlite` 는 문법 강조 탐지에는 남기고 기본 프로그램 등록에서만 제외한다 (`assoc::UNREGISTERED_EXTENSIONS`).

### 작업 내용
1. **배포 스크립트**: `scripts/dist.sh` 에 실행 권한(git 100755)을 주고, `CARGO_TARGET_DIR` 을 설정한 환경에서도 산출물을 찾도록 수정했다.
2. **배포판 생성**: WSL1 Ubuntu 22.04 에서 `scripts/dist.sh linux-x64` 성공(약 15분). `dist/mdx-0.1.0-linux-x86_64.tar.gz` (15.3MB).
3. **의존 패키지 목록 정정** (`docs/USER_GUIDE.md`): 기존 목록대로만 설치하면 `libxkbcommon-x11-0` 이 없어 **GUI 가 시작하자마자 패닉으로 종료**했다. 라이브러리를 하나씩 가려(`dlopen` 가로채기) 필수 여부를 확인했고, 불필요한 `libfontconfig1` 과 소스 빌드용 `-dev` 패키지 안내를 뺐다. 한글 글꼴, 파일 대화상자(`zenity` / 포털) 요구 사항을 추가했다.

### 검증 (WSL1 Ubuntu 22.04, 배포 `tar.gz` 를 풀어 실행)
- Linux `cargo test --workspace`: 111개 통과, 실패 0. `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- Windows `cargo test --workspace` 와 Windows·Linux 타깃 `clippy` 도 재확인.
- CLI(`--version`, `--info`), 요구 glibc 2.35.
- X11(Xvfb): 스플래시, 문법 강조, 키 입력·저장, Markdown 문서 모드·Mermaid·한글, 단일 인스턴스, `zenity` 파일 대화상자, 실행 중 창에 대한 `mdx-mcp`(도구 67개), 설정 창, 「기본 프로그램」 탭에서 등록·해제(`gio` 로 확인), 휴대용 모드.
- `--bench-large 1024`: 메모리 최고 37.8MB. GUI 상주 약 85MB.

### 확인하지 못한 것
- **Wayland 세션**: 헤드리스 `weston` 에서 배포판이 세그멘테이션 폴트로 종료했다. 같은 환경에서 `weston-simple-egl` 예제도 똑같이 죽어(`simple-shm` 은 정상) 이 환경의 EGL 문제로 보이지만, MDX 가 Wayland 에서 정상인지는 판단할 수 없다. 실제 Wayland 데스크톱에서 확인 필요. 문서에 XWayland 우회 방법(`WAYLAND_DISPLAY= ./mdx`)을 적었다. Wayland 용 패키지 중 `libwayland-cursor0` 은 실행으로 확인하지 못했다.
- 실제 데스크톱 환경(GNOME/KDE), 하드웨어 GPU, Linux 한글 IME 입력, CUPS 인쇄.

### 발견했지만 고치지 않은 것
- Markdown 문서 모드의 **표 테두리와 행 배치가 어긋난다** (Linux 화면에서 확인, Windows 는 비교하지 않음).
- 필수 라이브러리가 없을 때 안내 문구 없이 패닉 메시지만 출력한다.
- `.github/workflows/ci.yml` 의 Linux 배포판은 `ubuntu-24.04` 에서 만들어 22.04 보다 높은 glibc 를 요구할 수 있다. 호환 범위를 넓히려면 `ubuntu-22.04` 로 바꾸는 것을 검토.
- cargo 1.100.1 은 `mdx-app`(`mdx-mcp`), `mdx-print`(`image`)의 미사용 의존성 경고를 낸다(기존 `Cargo.toml`).

### 변경 파일
- `scripts/dist.sh`, `crates/mdx-app/src/assoc.rs`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 인수인계 사항
- WSL 의 `/tmp` 검증 폴더(임시 Rust 툴체인 포함)는 삭제했다. 시험용으로 설치한 apt 패키지(`xvfb` `x11-xkb-utils` `libxkbcommon-x11-0` `fonts-nanum` `zenity` `weston` `gdb` 와 그 의존성)는 남아 있다.
- 남은 미완료 항목은 `11.4` (Linux ARM64 환경 필요) 뿐이다.

---

## 2026-12-14 — 언어별 기본 프로그램 등록, Linux 파일 연결, 「기본 프로그램」 탭 (Phase 17.4~17.6)

### 작업 내용
1. **공통 규칙 (`assoc.rs`)**: 대상 언어, OS 별 제외 확장자(Windows `.bat`/`.cmd`, Linux `.sh`/`.bash`/`.zsh`/`.ksh`, `.js` 는 D-23 에 따라 허용), 정렬(Markdown 최상단), 상태 모델, 화면·커맨드 공용 진입점을 모았다. 강조 지원 판정은 `mdx_syntax::supports_highlighting` 정적 표를 쓰고, 실제 문법 조회 결과와 같은지 테스트한다.
2. **Windows (`win_assoc.rs`)**: 언어 단위 ProgId(`MDX.Markdown`, `MDX.Source.<언어>`)로 확장했다. 기존 연결(HKCR 기본값·`OpenWithProgids`·`UserChoice`)이 있으면 `.ext` 기본값을 쓰지 않고 후보로만 등록한다. 언어 해제는 해당 항목만 지우고, 남은 언어가 없을 때만 공용 키를 지운다.
3. **Linux (`linux_assoc.rs`)**: `mdx-editor.desktop`, `mimeapps.list`, 필요한 확장자만 전용 MIME 유형(`text/x-mdx-ext-<확장자>`)을 만들고, 추가한 항목을 `mdx/file-associations.json` 에 기록해 그것만 되돌린다. 영상 등 비텍스트 유형, `text/plain`, 셸 스크립트·실행 파일을 함께 묶는 유형은 사용하지 않는다.
4. **화면/커맨드**: 「기본 프로그램」 탭에 언어 목록·선택 언어·상태·등록·해제를 두었다(「Windows 기본 앱 설정 열기」는 Windows 만). `app.registerFileAssociation` / `app.unregisterFileAssociation` / `app.fileAssociationStatus` 를 추가해 MCP 로도 제공한다. 기존 `app.*MdAssociation` 은 Windows 에 유지했다.

### 기존 동작에서 바뀐 점
- **확정 안내**: `SHOpenWithDialog` 대신 `ms-settings:defaultapps?registeredAppUser=MDX` 를 연다(확장자가 여러 개라 한 화면에서 고르도록).
- **기본 앱 판정**: Windows 11 의 `UserChoiceLatest` 를 먼저 읽는다. 이 PC 는 `UserChoice` 없이 `UserChoiceLatest` 만 있어 기존 코드로는 상태를 알 수 없었다.
- **`Applications\mdx.exe` 보존**: 다른 확장자에서 사용자가 `mdx.exe` 를 직접 골라 둔 경우 마지막 언어를 해제해도 이 키를 남긴다.
- **`.md` 등록**: 시스템 연결이 이미 있으면 `.md` 도 후보로만 등록한다(이전에는 `HKCU` 만 확인).

### 변경 파일
- 신규: `crates/mdx-app/src/{assoc.rs,linux_assoc.rs}`
- 수정: `crates/mdx-app/src/{win_assoc.rs,settings_ui.rs,state.rs,lib.rs}`, `crates/mdx-core/src/command.rs`, `crates/mdx-syntax/src/lib.rs`
- `assets/i18n/{ko.toml,en.toml}`, `README.md`, `docs/{USER_GUIDE.md,MCP_SETUP.md}`, `PLAN.md`, `HISTORY.md`

### 검증
- Windows `cargo test --workspace`: 115개 통과, 실패 0. Windows 등록 테스트는 격리 레지스트리 키만 사용.
- `cargo clippy --workspace --all-targets -- -D warnings`: Windows·Linux 타깃 모두 경고 0.
- **Linux 실제 실행 (WSL1 Ubuntu 22.04)**: `cargo test -p mdx-core -p mdx-syntax -p mdx-app` 71개 통과, `mdx-launcher`/`mdx-app`/`mdx-mcp` 링크 성공.
- **Linux 끝에서 끝까지 (격리 HOME)**: MCP 로 등록 → `gio mime` 에서 등록 유형만 `mdx-editor.desktop`, `.txt`/`.sh`/영상 `.ts`/`.m2ts` 는 그대로 → `gio launch` 로 공백·`$`·한글 경로 전달 확인 → 해제 후 `mimeapps.list` 원복.
  - 이 검증에서 결함 2건을 발견해 수정: ① `globs2` 의 `cs` 패턴 사본 때문에 C 등록이 C++ 유형까지 지정, ② 실행 파일 경로에 `%` 가 있으면 GLib 이 `.desktop` 을 무시 → 등록 거부로 처리.
- **Windows 실제 레지스트리**: 읽기 전용 조회만 수행(`.md` 만 MDX 기본 앱으로 판정 = 현재 상태와 일치).
- **화면**: Windows 설정 창을 캡처해 목록·선택 표시·경고 문구 배치 확인.

### 확인하지 못한 것
- Windows 실제 등록·해제와 기본 앱 설정 페이지 열기: 이 PC 의 `.md` 가 이미 `C:\Apps\MDX\mdx.exe` 로 연결되어 있어 바꾸지 않았다. 배포판에서 수동 확인 필요.
- Linux 의 「기본 프로그램」 탭 화면, 실제 데스크톱 환경(GNOME/KDE 파일 관리자)의 더블클릭 동작. `<데스크톱>-mimeapps.list` 가 따로 있으면 그쪽이 우선하며 상태 조회는 이를 보지 않는다.
- Windows ARM64 빌드는 이번에 확인하지 않았다.

### 인수인계 사항
- Linux 해제 후에도 `update-mime-database` 가 만든 `~/.local/share/mime` 캐시 파일은 남는다(정의 내용은 비워짐).
- `.ts`, `.mts`, `.svg` 처럼 다른 용도와 겹치는 확장자는 언어 표대로 등록된다. Linux 에서 `.mts` 를 등록하면 같은 확장자의 영상 파일도 MDX 로 연결된다. `.sqlite` 는 위의 D-24 참고.
- **11.3 관련**: 이 PC 의 WSL 이 다시 실행되어 Linux 링크와 테스트가 가능했다. GUI 실행과 `dist.sh` 는 확인하지 않아 `11.3` 은 미완료로 둔다. 검증용 Rust 툴체인은 WSL `/tmp` 에 설치했다가 삭제했다.
- WSL 의 cargo 1.100.1 은 `mdx-app` 의 `mdx-mcp` 미사용 의존성 경고를 낸다(기존 `Cargo.toml`, 이번 변경 아님).

---

## 2026-12-14 — 파일 툴바 및 Material Icons 적용 (Phase 17.2)

### 작업 내용
1. 메뉴 바로 아래 전체 폭의 파일 툴바를 추가하고 「새 파일」·「저장」·「다른 이름으로 저장」·「불러오기」 순서로 버튼을 배치했다. 높이는 메뉴 줄과 동일한 본문 글꼴 높이 기준으로 계산한다.
2. 기존 `file.new` / `file.save` / `file.saveAs` / `file.open` 커맨드를 재사용하고, 각 버튼에 명령 이름과 단축키를 포함한 툴팁을 추가했다.
3. `assets/images/note_add_*.svg`, `folder_open_*.svg`, `save_*.svg`, `save_as_*.svg` 를 바이너리에 포함해 `resvg` 로 1회 래스터화한 뒤 텍스처를 캐싱했다. 아이콘 색상은 현재 테마의 글자색을 따라 밝은/어두운 테마 모두에서 식별 가능하도록 했다.
4. 아이콘 파싱 실패 시 사용자에게 오류를 알리고 기존 동작을 수행하는 문자 버튼으로 폴백하도록 했다.
5. Google Material Icons 의 Apache License 2.0 출처·사용 파일·사용 위치를 `THIRD_PARTY_NOTICES.md` 에 추가하고 `scripts/gen_notices.ps1` 에도 반영해 고지가 자동 생성 때 유지되도록 했다.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `crates/mdx-app/Cargo.toml`, `Cargo.lock`
- `THIRD_PARTY_NOTICES.md`, `scripts/gen_notices.ps1`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 17개 통과, 실패 0 (`renders_all_toolbar_svg_assets` 포함).
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo clippy -p mdx-app --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `cargo run -p mdx-launcher -- --measure-mem 0.75`: GUI 정상 기동·종료, `renderer=glow`, `private_mb=61.69`, `working_set_mb=116.36`.
- `scripts/gen_notices.ps1`: 520개 크레이트와 Material Icons 고지를 포함해 문서 재생성 성공.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 툴바 아이콘은 외부 배포 파일 경로를 읽지 않고 빌드 결과에 포함되므로, 배포 스크립트에 `assets/images` 폴더를 별도로 복사할 필요는 없다.
- SVG는 원본 색상 `#e3e3e3` 으로 래스터화하되 egui 버튼의 텍스트 색상 틴트를 적용하므로 테마 전환에 따라 재래스터화하지 않는다.
- 다음 미완료 Phase 17 작업은 `17.4`(공통/Windows 기본 프로그램 등록 규칙)부터다.

---

## 2026-12-14 — 설정 창 5개 탭 분리 (Phase 17.3)

### 작업 내용
1. 설정 창 상태에 현재 선택 탭(`SettingsTab`)을 추가하고 「일반」·「글꼴」·「편집기」·「Git·MCP」·「기본 프로그램」 5개 탭 UI를 구성했다.
2. 기존 설정 항목의 동작과 즉시 TOML 저장 방식을 유지하면서, 선택한 탭의 영역만 렌더링하도록 설정 본문을 분리했다.
3. Windows 의 기존 `.md` 파일 연결 등록 영역을 「기본 프로그램」 탭으로 이동했다. 같은 탭은 Linux 빌드에서도 표시하며, Linux 파일 연결 구현은 `17.5`에서 연결하도록 공용 진입점을 남겼다.
4. 새 기본 프로그램 탭 라벨과 Linux 안내 문구의 한국어/영어 리소스를 추가하고, 5개 탭을 순서대로 렌더링하는 단위 테스트를 추가했다.

### 변경 파일
- `crates/mdx-app/src/{state.rs,settings_ui.rs}`
- `assets/i18n/{ko.toml,en.toml}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 16개 통과, 실패 0 (`renders_every_settings_tab` 포함).
- `cargo test -p mdx-core i18n`: 2개 통과, 실패 0.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo clippy -p mdx-app --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- `17.2` 는 이미지 생성이 필요한 사용자의 요청에 따라 건너뛰었으며 `PLAN.md` 에서 미완료로 유지했다.
- 다음 연결 작업은 `17.4`/`17.5` 의 OS 별 등록 기능과 `17.6` 의 언어별 기본 프로그램 UI다.
- Linux 타깃 검증을 위해 이 PC 의 `rustup` 에 `x86_64-unknown-linux-gnu` 표준 라이브러리를 설치했다.

---

## 2026-12-14 — 열린 파일 탭 줄 전체 폭 확장 (Phase 17.1)

### 작업 내용
1. 열린 파일 탭 줄을 `CentralPanel` 안에서 메뉴 바로 다음의 독립 `Panel::top` 으로 이동했다.
2. 탭 패널을 좌측 사이드바보다 먼저 배치해 사이드바가 열려 있어도 메뉴·상태 표시줄처럼 창 전체 폭(사이드바 위 포함)을 차지하도록 했다.
3. 탭 내용이 짧은 경우에도 배경과 테두리가 가용 폭 전체를 유지하도록 탭 프레임의 최소 폭을 적용했다.
4. 개별 탭의 좌측 정렬·크기, 새 파일·닫기·탭 전환, Markdown 「문서 / 텍스트」 전환 버튼의 우측 배치는 유지했다.

### 변경 파일
- `crates/mdx-app/src/app.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 15개 통과, 실패 0.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo run -p mdx-launcher -- --measure-mem 0.75`: GUI 정상 기동·종료, `renderer=glow`, `private_mb=59.26`, `working_set_mb=117.80`.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 다음 작업 단위는 `17.2`(메뉴 바로 아래 새 파일/저장/다른 이름으로 저장/불러오기 툴바 추가)이다.
- 탭 줄 폭 초과 시 스크롤 처리는 기존과 같이 Phase 17 범위에 포함하지 않았다.

---

## 2026-12-14 — `.js` 기본 프로그램 등록 허용 확정 (D-23)

### 확정된 결정
- **D-23 (B안)**: `.js` 는 제외하지 않고 모든 OS 에서 등록을 허용한다. Windows 에서 직접 실행이 가능하지만 개발자가 자주 쓰는 확장자이기 때문에 예외로 둔다.

### 작업 내용
1. `PLAN.md` 의 `17.4` 에 결정을 반영. 소스 코드는 변경하지 않음.
2. Windows 의 `.js` 는 시스템에 실행 연결이 있어 `17.4` 의 「기존 연결 보호」에 따라 후보로만 등록되므로, 「등록 완료」가 아니라 Windows 에서 확정하라는 안내를 내도록 `17.4` 에 명시.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- 미결 결정 사항이 남아 있지 않음을 확인.

### 인수인계 사항
- 아래 계획 등록 기록의 「구현 전에 D-23 확인」은 해소되었다.
- 현재 `win_assoc.rs` 의 안내 분기는 `UserChoice` 가 다른 앱일 때만 선택 창을 띄운다. `UserChoice` 없이 시스템(HKLM) 연결만 있는 `.js` 같은 경우도 확정 안내가 나가도록 `17.4` 에서 판정을 넓혀야 한다.

---

## 2026-12-14 — 기본 프로그램 등록 확장 작업 계획 추가 (Phase 17.4~17.6)

### 작업 내용
1. 사용자 요청을 `PLAN.md` 에 반영. 소스 코드는 변경하지 않음.
   - 기본 프로그램 등록 대상을 `.md` 에서 문법 강조를 지원하는 언어의 소스 파일 확장자로 확장 (`17.4`).
   - 설정 창에 「기본 프로그램」 탭을 따로 두고, 언어 선택 후 「기본 프로그램 등록」 버튼으로 등록. 목록 최상단은 Markdown (`17.6`).
   - `.bat`, `.cmd` 처럼 OS 가 직접 실행하는 확장자는 목록과 등록에서 제외. 단 Windows 에서는 `.sh`, Linux 에서는 `.bat`·`.cmd` 를 등록할 수 있어야 한다.
   - 이에 따라 지금 Windows 전용인 등록 기능을 Linux 에도 추가 (`17.5`).
2. `PLAN.md` 목표 요약(추가 7)과 「위험 요소와 대응」에 항목 추가.
3. **정정**: 아래 D-22 확정 기록의 「설정 창 탭 4개, `.md` 등록 영역은 「일반」 탭」은 「5개 탭, 등록 영역은 「기본 프로그램」 탭」으로 바뀐다. D-19(Windows 전용 `.md` 등록)의 범위는 Linux 까지 넓어진다.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- 강조 지원 언어는 임시 테스트로 `SyntaxEngine::get_syntax` 결과를 확인한 뒤 테스트 파일을 삭제했다.
  - 지원 36개: Markdown, Rust, C, C++, C#, Java, Kotlin, Go, Python, JavaScript, TypeScript, JSON, YAML, TOML, XML, HTML, CSS, SQL, Shell Script, PowerShell, Batch, Lua, Ruby, PHP, Perl, R, Scala, Haskell, Objective-C, Objective-C++, LaTeX, Makefile, Dockerfile, INI, Properties, Diff.
  - 미지원 13개(등록 대상 아님): Plain Text(`.txt`, `.log`), SCSS, Less, Swift, Dart, F#, Visual Basic, Zig, Assembly, Protocol Buffers, CMake, Ignore, CSV.

### 인수인계 사항
- 현재 `win_assoc.rs` 는 `HKCU` 의 `.md` 기본값이 비어 있으면 MDX ProgId 를 써 넣는다. 이 방식을 다른 확장자에 그대로 확장하면 시스템의 기존 연결(예: Python 설치 시의 `.py` 실행)을 가리므로 `17.4` 에서 바꾼다.
- 작업자 해석: `.ps1`(Windows 기본 동작은 편집기로 열기), `.py`·`.rb`·`.pl` 등(별도 인터프리터 설치 필요)은 「OS 가 직접 실행」에 넣지 않고 등록 가능으로 두었다. `.vbs` 는 Visual Basic 이 강조 미지원이라 목록에 없다.
- Linux 는 이 PC 에서 실기 확인을 할 수 없다 (`11.3` 과 같은 제약).
- `Makefile`, `Dockerfile`, `CMakeLists.txt` 처럼 확장자 없는 파일 이름은 확장자 연결로 등록할 수 없다.
- 확장 기능이 추가한 언어는 계획 범위에 넣지 않았다 (내장 언어 표 기준).
- 구현 전에 위의 `D-23` 을 확인한다. 구현 순서: `17.1` → `17.2` → `17.3` → `17.4` → `17.5` → `17.6`.

---

## 2026-12-14 — Phase 17 결정 사항 확정 (D-21, D-22)

### 확정된 결정
- **D-21 (A안)**: 탭 줄은 사이드바가 열려 있어도 창 전체 폭(사이드바 위까지)을 차지한다.
- **D-22 (B안)**: 「Git·MCP」를 별도 탭으로 분리한다. 설정 창 탭은 「일반」·「글꼴」·「편집기」·「Git·MCP」 4개다.

### 작업 내용
1. `PLAN.md` 의 `17.1`, `17.3` 에 결정 내용을 반영. 소스 코드는 변경하지 않음.
2. Windows 전용 `.md` 기본 프로그램 등록 영역은 Git·MCP 와 관련이 없어 「일반」 탭에 두는 것으로 정리했다 (작업자 판단).

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `17.1` ~ `17.3` 은 `[ ]` 상태이며 미결 결정 사항은 남아 있지 않다.

### 인수인계 사항
- 아래 Phase 17 계획 등록 기록의 「D-21, D-22 확인」 항목은 해소되었고, `17.3` 의 탭 구성은 3개가 아니라 4개다.
- 다음 작업 단위는 `17.1` → `17.2` → `17.3` 구현이다.

---

## 2026-12-14 — 탭 줄·툴바·설정 탭 작업 3건 계획 등록 (Phase 17)

### 작업 내용
1. `PLAN.md` 목표 요약에 「추가 6」을 `Phase 17` 로 연결.
2. 다음 3건을 미완료 항목으로 등록.
   - `17.1` 탭 목록 영역을 가로 전체로 확장 (탭 크기·좌측 정렬 유지).
   - `17.2` 메뉴 아래 가로 전체 툴바 (새 파일, 저장, 다른 이름으로 저장, 불러오기 아이콘, 높이는 메뉴 줄과 동일).
   - `17.3` 설정 창을 「일반」·「글꼴」·「편집기」 탭으로 분리.
3. 소스 코드는 변경하지 않음.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `17.1` ~ `17.3` 이 `[ ]` 상태로 등록되었고 기존 항목의 체크 상태는 바꾸지 않았다.

### 인수인계 사항
- 구현 전에 위의 `D-21`, `D-22` 를 확인한다.
- `17.1`: 코드상 `app.rs` 의 `draw_tab_bar` 는 `egui::Frame` 이 내용 폭에 맞춰져, Markdown 파일(우측 모드 버튼이 폭을 채움)이 아니면 배경이 탭 폭까지만 그려진다. 탭 줄이 `CentralPanel` 안에 있으므로 D-21 A안은 사이드바보다 먼저 `Panel::top` 으로 옮겨야 한다.
- `17.2`: `mdx_menubar` 패널 바로 다음에 `Panel::top` 을 추가한다. 「다른 이름으로 저장」에 맞는 글꼴 기호가 없을 수 있어 아이콘은 `Painter` 로 직접 그리는 방식을 권장한다.
- 탭이 창 폭을 넘을 때의 처리(스크롤 등)는 이번 범위에 포함하지 않았다.

---

## 2026-12-14 — 한글 입력 수동 확인 (Phase 16.3 후속)

### 작업 내용
- 사용자가 실제 창(Windows x64)에서 한글 입력이 정상 동작함을 확인. 아래 16.3 기록의 「한글 IME 조합 입력 수동 확인 필요」 항목은 Windows x64 에 대해 해소됨.

### 변경 파일
- `HISTORY.md`

### 검증
- 사용자 수동 확인 (Windows x64).

### 인수인계 사항
- Windows ARM64 와 Linux(x86-64) 의 한글 입력은 확인되지 않았다.

---

## 2026-12-14 — Markdown 이외 파일은 열자마자 바로 편집 (Phase 16.3)

### 작업 내용
1. **원인**: 편집 영역의 egui Id(`editor_id`)가 실제 위젯에 연결되어 있지 않아, 클릭으로 준 포커스를 egui 가 다음 프레임에 회수했다. 헤드리스 재현에서 클릭 후 한 글자만 입력되고 포커스가 사라지는 것을 확인. `ui.interact(rect, editor_id, ..)` 로 연결해 해결.
2. **자동 포커스**: Markdown 이 아닌 파일과 새 파일은 열거나 탭을 전환하면 클릭 없이 입력할 수 있다 (`AppState::claim_editor_autofocus`). 확인 모달이 떠 있으면 포커스를 가져오지 않는다.
3. **포커스가 유지되면서 드러난 문제 수정**
   - 방향키·Tab·Esc 가 포커스를 다른 위젯으로 옮기지 않도록 잠금 (`EDITOR_KEY_FILTER`).
   - Ctrl+Tab 이 들여쓰기를 넣지 않도록 제외.
   - Space/Enter 의 egui 가짜 클릭으로 커서가 마우스 위치로 튀지 않도록 `clicked_by(Primary)` 사용.
   - 확인 모달 뒤의 문서에 입력되지 않도록 `accept_input` 옵션 추가.
4. **비 Markdown 파일이 읽기 전용에 갇히는 경로 차단** (`DocumentTab::normalize_view_mode`)
   - 문서 모드의 `.md` 를 `.txt` 등으로 「다른 이름으로 저장」, 또는 언어를 수동 변경한 경우 텍스트 모드로 전환.
   - `markdown.setMode` 명령/MCP 는 비 Markdown 파일의 문서 모드 요청을 거부.
5. Markdown 파일의 「문서 / 텍스트」 동작은 그대로다 (열면 문서 모드, 텍스트 모드 전환 후에는 클릭하여 입력).
6. `docs/USER_GUIDE.md` 에 「바로 입력」 안내 추가.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `document.rs`, `editor_widget.rs`, `state.rs`
- `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 98개 통과, 실패 0. 신규 테스트는 `editor_widget` 5개, `state` 1개.
- 수정 일부(위젯 Id 연결, `clicked_by`, Ctrl+Tab 제외)를 임시로 되돌리면 `editor_widget` 신규 테스트 5개가 모두 실패함을 확인한 뒤 원복.
- `cargo clippy --workspace --all-targets -- -D warnings` (Windows): 경고 0.
- **Linux 타깃 `clippy` 는 실행하지 못함**: 이 PC 툴체인에 `x86_64-unknown-linux-gnu` 표준 라이브러리가 설치되어 있지 않음 (설치 목록은 `x86_64-pc-windows-msvc` 뿐). 이번 diff 에는 OS 별 조건부 컴파일 코드가 없음.
- 실행 확인: `mdx.exe --measure-mem 1.5` — `AGENTS.md` private 60.74MB, `Cargo.toml` private 56.73MB (renderer=glow), 정상 종료.
- 참고: 첫 `cargo test --workspace` 는 `mdx_core` 테스트 실행 파일이 로딩 단계(시스템 DLL 만 로드, CPU 0초)에서 1시간 40분간 멈춰 중지했다. 재실행은 12초 만에 통과했으며, 멈춘 원인은 확인하지 못함.

### 인수인계 사항
- 실제 창에서의 **한글 IME 조합 입력**은 헤드리스로 확인할 수 없어 수동 확인이 필요하다.
- 자동 포커스는 파일 열기·탭 전환 때만 동작한다. 줄 이동, 메뉴, 스크롤바 등을 누른 뒤에는 편집 영역을 다시 클릭해야 한다.
- 기존 특이 동작(미수정): Ctrl+K 조합은 O/Esc 를 누를 때까지 대기 상태로 남는다. O 보다 Ctrl 을 먼저 떼면 폴더 열기 창이 뜨면서 편집기에 "o" 도 입력되고, 실수로 Ctrl+K 를 누른 뒤 처음 친 "o" 는 폴더 열기 창을 띄운다. 포커스가 유지되게 되어 전보다 눈에 띌 수 있다.
- Linux 타깃 검사를 다시 하려면 `rustup target add x86_64-unknown-linux-gnu` 가 필요하다.
- 남은 미완료 항목은 `11.3`, `11.4` (Linux 호스트 필요) 뿐이다.

---

## 2026-12-14 — Tab 입력 시 대체 공백 개수 설정 지원 (Phase 16.2)

### 작업 내용
1. `AppConfig::tab_size` 의 허용 범위를 1~16으로 정의하고, 구버전·외부 TOML 및 저장 시 적용되는 보정 기능을 추가.
2. 설정 화면의 「Tab 입력 시 공백 삽입」 아래에 공백 개수를 직접 입력하는 `DragValue` 컨트롤을 추가하고, 공백 삽입이 꺼져 있을 때는 비활성화.
3. 실제 Tab 입력과 선택 줄 들여쓰기, Shift+Tab 내어쓰기가 동일한 보정된 공백 개수를 사용하도록 연결.
4. 구버전 설정 기본값 4, 사용자 지정 공백 개수의 저장·복원, 범위 밖 값 보정 단위 테스트를 보강하고 `PLAN.md` 의 `16.2`를 완료 처리.

### 변경 파일
- `crates/mdx-core/src/config.rs`, `crates/mdx-app/src/settings_ui.rs`, `crates/mdx-app/src/editor_widget.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-core -p mdx-app` 통과.
- `cargo clippy -p mdx-app -p mdx-core --all-targets -- -D warnings` 통과.

### 인수인계 사항
- 다음 작업 단위는 `16.3` (Markdown 이외 파일을 연 즉시 편집 가능하도록 모드 처리 개선)이다.
- Tab 공백 개수 기본값은 기존 값인 4이며, 외부 설정값은 실제 사용 전에 1~16 범위로 보정된다.

---

## 2026-12-14 — 언어·글꼴 목록 선택 항목 텍스트 좌측 정렬 (Phase 16.1)

### 작업 내용
1. 프로그래밍 언어 선택 창의 각 선택 버튼을 `Button::left_text` 기반으로 렌더링해, 전체 폭 행과 선택 상태는 유지하면서 항목 텍스트를 좌측 정렬.
2. 설정 화면 글꼴 목록의 「시스템 기본값」 및 글꼴 후보 행에도 동일한 좌측 정렬 방식을 적용.
3. `PLAN.md` 의 `16.1` 을 완료 처리.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `crates/mdx-app/src/settings_ui.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo check -p mdx-app` 통과.
- `cargo test -p mdx-app` 통과.

### 인수인계 사항
- 다음 작업 단위는 `16.2` (「Tab 입력 시 공백 삽입」 기능의 대체 공백 개수 설정 입력 및 실제 입력 동작 연동)이다.
- 좌측 정렬은 기존 전체 폭 `selectable` 버튼의 선택·클릭·스크롤 동작을 그대로 유지한 상태로 라벨 배치에만 적용했다.

---

## 2026-12-14 — 후속 UI·편집 설정 작업 3건 계획 등록 (Phase 16)

### 작업 내용
1. `PLAN.md` 목표 요약에 UI 목록 정렬, Tab 공백 개수 설정, 비-Markdown 파일 즉시 편집 요구사항을 `Phase 16`으로 연결.
2. 다음 3건을 각각 미완료 체크 항목으로 등록.
   - 프로그래밍 언어 선택 창 및 설정 화면 글꼴 목록의 선택 항목 텍스트 좌측 정렬.
   - 설정 화면의 「Tab 입력 시 공백 삽입」에서 대체할 공백 개수 입력 지원.
   - Markdown 이외 파일을 연 즉시 편집 가능하도록 개선.
3. 실제 소스 코드와 사용자 동작은 변경하지 않고 문서에 작업 사항만 등록.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `PLAN.md` 에 `16.1` ~ `16.3` 이 `[ ]` 상태로 등록되었고, 기존 완료 항목은 변경되지 않았음을 확인.
- 소스 코드 파일은 변경하지 않음.

### 인수인계 사항
- 다음 작업 단위는 `Phase 16` 구현이며, `16.1` → `16.2` → `16.3` 순서로 진행할 수 있다.
- `16.3` 구현 시 Markdown 파일의 기존 초기 문서 모드 및 「문서 / 텍스트」 전환 동작을 유지해야 한다.

---

## 2026-12-06 — 프로젝트 라이선스를 Apache License 2.0 으로 변경 (D-14 정정)

### 정정 내용 (D-14)
- 기존 `D-14` 에서 확정했던 프로젝트 라이선스 `MIT` 를 사용자 요청에 따라 **`Apache-2.0` (Apache License, Version 2.0)** 으로 변경했다.
- 제3자 구성 요소(Visual Studio Code MIT 이식 코드 및 의존 크레이트)의 원본 라이선스 고지(`THIRD_PARTY_NOTICES.md`, `mdx-git` 출처 주석 등)는 그대로 유지했다.

### 작업 내용
1. `LICENSE` 파일을 Apache License, Version 2.0 (January 2004) 전문 및 저작권 고지(`Copyright 2026 MDX Contributors (HJOW)`)로 교체.
2. 루트 `Cargo.toml` 의 `[workspace.package].license` 를 `"Apache-2.0"` 으로 변경하고, 워크스페이스 하위 11개 크레이트(`crates/*/Cargo.toml`) 모두에 `license.workspace = true` 를 명시해 `cargo metadata` 기준 전 크레이트가 `Apache-2.0` 을 상속하도록 통일.
3. Windows 실행 파일 리소스(`crates/mdx-launcher/build.rs` 의 `LegalCopyright`), `README.md`, 자체 작성 문법 정의 7종(`assets/syntaxes/*.sublime-syntax`) 및 `crates/mdx-syntax/src/lib.rs`, `PLAN.md` 의 MDX 자체 라이선스 표기를 `Apache License 2.0` 으로 갱신.

### 변경 파일
- `LICENSE`, `Cargo.toml`, `README.md`, `PLAN.md`, `HISTORY.md`
- `crates/*/Cargo.toml` (11개 전체)
- `crates/mdx-launcher/build.rs`, `crates/mdx-syntax/src/lib.rs`
- `assets/syntaxes/{dockerfile,ini,kotlin,powershell,sql,toml,typescript}.sublime-syntax`

### 검증
- `cargo metadata --no-deps --format-version 1`: 워크스페이스 11개 크레이트 모두 `license = "Apache-2.0"` 확인.
- `cargo check --workspace` 통과 및 `THIRD_PARTY_NOTICES.md` 제3자 MIT 고지 보존 확인.

### 인수인계 사항
- 새로 배포판을 패키징(`scripts\dist.bat` / `scripts/dist.sh`)하면 변경된 Apache-2.0 `LICENSE` 와 `mdx.exe` 의 `LegalCopyright` 버전 정보가 자동 반영된다.

---

## 2026-12-06 — SQL 문법 강조, 프로그래밍 언어 선택 창 UI 개선 및 배포판 최종 검증 (Phase 15 & Phase 12.5)

### 작업 내용
1. **SQL 문법 강조 지원 (`15.1`, `15.2`, `15.3`)**:
   - `assets/syntaxes/sql.sublime-syntax`: MIT 라이선스 자체 작성 SQL 문법 정의 추가(표준 ANSI SQL CTE·윈도우 함수·DDL/DML/TCL 및 PostgreSQL `$$...$$`·`::`, MySQL `#` 주석·백틱, T-SQL `[...]`·`@var`, PL/SQL `:bind`, `$1` 파라미터, 다중 줄 주석/문자열).
   - `crates/mdx-syntax/src/lib.rs`: `EXTRA_SYNTAXES` 에 `sql` 및 방언 별칭(`postgres`, `postgresql`, `mysql`, `mariadb`, `sqlite`, `tsql`, `plsql`) 등록 및 `get_syntax` 대소문자 정규화(거대 기본 문법 세트 초기화 없이 경량 지연 컴파일).
   - `crates/mdx-core/src/language.rs`: `sql` 확장자를 `["sql", "ddl", "dml", "psql", "pgsql", "mysql", "sqlite"]` 로 보강.
   - `crates/mdx-markdown/src/layout.rs`: Markdown 문서 모드 ```` ```sql ```` 코드 블록 강조 단위 테스트 추가.
2. **프로그래밍 언어 선택 창 UI 점검 및 개선 (`crates/mdx-app/src/app.rs`, `state.rs`)**:
   - 기존 점검에서 발견한 결함(검색창 없음, 현재 선택 언어 미표시, 불균일한 버튼 폭, 정렬 부재, 확장자 힌트 없음, `Enter` 선택 불가, 메뉴/상태표시줄 호출 경로 불일치, 비-Markdown 언어 전환 시 `view_mode` 미보정, 커스텀 확장 언어 이름 조회 누락, `lang_picker_*` i18n 하드코딩)을 모두 개선.
   - `draw_language_picker`, `filter_and_sort_languages`, `format_language_picker_row` 구현: `Plain Text` 최상단 고정 + 이름순 정렬, 이름/ID/확장자(`.ddl` 등) 실시간 검색 + 열림 시 자동 포커스 + `Enter` 첫 항목 즉시 선택 + `Esc` 닫기, 현재 언어 배지 및 `✓` 선택 강조, 균일한 전체 폭 행(`420pt` 기본 폭), 일치 개수 표시.
   - 메뉴 바(`보기 → 언어 지정…`, `보기 → 설정`) 및 상태 표시줄 클릭이 모두 커맨드 레지스트리(`VIEW_SET_LANGUAGE`, `VIEW_SETTINGS`)를 경유해 검색 초기화/포커스 동작이 일관되도록 정리.
3. **사용자 문서 갱신 및 최종 배포판·용량·메모리·MCP 검증 (`12.5`, `15.3`)**:
   - `README.md`, `docs/USER_GUIDE.md` 를 경량 런처+동적 라이브러리 구조, 별도 설정 창/기본 글꼴, Windows `.md` 기본 프로그램 등록, SQL 문법 강조, 개선된 언어 선택 창에 맞게 최신화.

### 변경 파일
- `assets/syntaxes/sql.sublime-syntax`
- `crates/mdx-core/src/language.rs`
- `crates/mdx-syntax/src/lib.rs`
- `crates/mdx-markdown/src/layout.rs`
- `crates/mdx-app/src/{app.rs,state.rs}`
- `README.md`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **91개 통과, 실패 0** (SQL 다중 줄 주석/방언 테스트, Markdown SQL 코드 블록 테스트, 언어 선택 창 정렬/검색 테스트, Windows `.md` 격리 레지스트리 테스트, 폰트 메타데이터 스캔 테스트, 런처 경로 해석 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `scripts\dist.bat x64` (`dist\mdx-0.1.0-windows-x86_64.zip`, `12,719,378` B):
  - **`mdx.exe`: `306,688` B (약 299.5 KB — 기존 단일 실행 파일 대비 ~99% 감소)**
  - `mdx_app.dll`: `30,169,600` B (동일 폴더 배치)
  - `mdx-mcp.exe`: `830,464` B
- `scripts\dist.bat arm64` (`dist\mdx-0.1.0-windows-arm64.zip`, `11,623,600` B):
  - **`mdx.exe`: `300,544` B (약 293.5 KB)**
  - `mdx_app.dll`: `24,689,664` B (동일 폴더 배치)
  - `mdx-mcp.exe`: `719,872` B
- 배포판(`dist\mdx-0.1.0-windows-x86_64\`) 실행 실측:
  - `mdx.exe --measure-mem 1.5`: `renderer=glow private_mb=105.03 working_set_mb=97.92` (512MB 이내).
  - `mdx.exe --bench-large 1024` (1GB, 13,421,774줄): `elapsed_s=5.84 peak_private_mb=35.68 peak_working_set_mb=42.06` (512MB 이내).
  - `mdx-mcp.exe --headless`: `initialize` + `tools/list` 정상 응답 및 `app_registerMdAssociation` 노출 확인.

### 인수인계 사항
- 로컬 Windows 환경에서 수행 가능한 모든 단계(Phase 0~10, Phase 11 중 `11.1`/`11.2`/`11.5`~`11.8`, Phase 12~15 전체 + 언어 선택 창 UI 개선)를 완료했다.
- 남은 미실행 항목은 Linux 호스트 전용 검증 2건(`11.3` Linux x86-64 실기 배포/실행, `11.4` Linux ARM64 → Windows ARM64 교차 빌드)뿐이며, `.github/workflows/ci.yml` 및 `scripts/dist.sh`(`libmdx_app.so`/`mdx_app.dll` 포함)에 자동화 구성이 완료되어 있다.

---

## 2026-12-06 — Windows 전용 `.md` 파일 기본 프로그램 등록 기능 구현 (Phase 14)

### 작업 내용
1. **Windows 전용 파일 연결 모듈 (`crates/mdx-app/src/win_assoc.rs`, `14.1`, `14.2`, `14.4`)**:
   - 관리자 권한 없이 동작하는 현재 사용자 레지스트리(`HKCU\Software\Classes\MDX.Markdown`, `Applications\mdx.exe`, `.md\OpenWithProgids`, `MDX\Capabilities\FileAssociations`, `RegisteredApplications`) 등록/해제 및 실행 파일 경로 일치 여부 조회(`MdAssocStatus`) 구현.
   - 변경 직후 `SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ...)` 로 탐색기 연결 캐시를 즉시 갱신하고, 이미 다른 프로그램이 Windows `UserChoice` 에 고정되어 있는 경우 OS 보안 정책을 우회하지 않고 공식 `SHOpenWithDialog` 또는 `ms-settings:defaultapps` 로 사용자가 확정할 수 있도록 안내.
   - 실제 사용자 연결을 건드리지 않도록 `HKCU\Software\MDX_AssocTest_<pid>` 임시 하위 키로 격리한 등록/경로 불일치 감지/재등록/해제 단위 테스트 추가.
2. **커맨드 및 별도 설정 창 UI (`14.3`)**:
   - `mdx_core::command::ids`: `APP_REGISTER_MD_ASSOCIATION` / `APP_UNREGISTER_MD_ASSOCIATION` 추가 및 Windows 빌드(`#[cfg(windows)]`)에서만 레지스트리 등록.
   - `settings_ui.rs`: Windows 전용 「Windows 파일 연결 (.md)」 섹션 추가(상태 표시, 등록/해제 버튼, Windows 기본 앱 설정 열기 버튼; Linux 빌드에서는 완전 제외).

### 변경 파일
- `crates/mdx-core/src/command.rs`
- `crates/mdx-app/src/{lib.rs,win_assoc.rs,state.rs,settings_ui.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **88개 통과, 실패 0** (`win_assoc::tests::registers_detects_path_change_and_unregisters_in_isolated_registry_root` 통과).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0 (Linux 조건부 컴파일 경로 검증).

### 인수인계 사항
- 다음 작업 단위: **Phase 15 (SQL 문법 강조 지원)** 및 **프로그래밍 언어 선택 창 UI 점검·개선**.

---

## 2026-12-06 — 별도 OS 설정 창 분리 및 기본 글꼴 설정 기능 구현 (Phase 13)

### 작업 내용
1. **별도 OS 설정 창 (`13.1`)**:
   - `crates/mdx-app/src/settings_ui.rs` 신설: `egui::Context::show_viewport_immediate` 를 사용해 설정 창을 메인 창과 분리된 독립 OS 창으로 표시(다중 뷰포트 미지원 환경은 `ViewportClass::EmbeddedWindow` 폴백).
   - 창 닫기(`close_requested`)·`Esc` 닫기 및 이미 열려 있을 때 재호출 시 `ViewportCommand::Focus` 전송 연동.
2. **기본 글꼴 설정 코어·경량 스캔·즉시 반영 (`13.2`, `13.3`, `13.4`)**:
   - `mdx_core::config::AppConfig` 에 `font_family: Option<String>` 추가 및 구버전 TOML 하위 호환 테스트 보강.
   - `crates/mdx-app/src/fonts.rs`: Windows 레지스트리(`HKLM`/`HKCU` Fonts) 및 Linux `fc-list`/표준 폰트 폴더에서 파일 바이트를 읽지 않고 패밀리명·파일 경로·TTC 인덱스 메타데이터만 경량 수집(`discover_available_fonts`)하여 512MB 메모리 상한을 보호하고, 사용자가 선택한 글꼴 파일 1종만 온디맨드 로드(`ctx.set_fonts`)하여 재시작 없이 즉시 반영.
   - 설정 창 내 기본 글꼴 검색/목록 선택, 「시스템 기본값」 복원, 실시간 한글·영문·코드 미리보기 UI 및 `assets/i18n/{ko,en}.toml` 문자열 리소스 추가.

### 변경 파일
- `crates/mdx-core/src/config.rs`
- `crates/mdx-app/src/{lib.rs,fonts.rs,settings_ui.rs,state.rs,app.rs}`
- `assets/i18n/{ko.toml,en.toml}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **87개 통과, 실패 0** (`fonts` 레지스트리 정규화·시스템 글꼴 스캔 테스트, `config` `font_family` 하위 호환 테스트, `i18n` 키 일치 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 14 (Windows 전용 `.md` 기본 프로그램 등록 — `HKCU\Software\Classes` 등록/해제, `SHChangeNotify`, 공식 기본 앱 선택 안내, 별도 설정 창 Windows 전용 섹션 및 격리 단위 테스트)**.

---

## 2026-12-06 — D-17~D-20 확정 및 주 구현 동적 라이브러리 분리·경량 런처·스플래시 구현 (Phase 12)

### 확정된 결정 (D-17 ~ D-20)
- **D-17**: (A) 초경량 런처(`mdx-launcher` → `mdx`) + 본체 `cdylib`(`mdx-app` → `mdx_app.dll` / `libmdx_app.so`) 명시적 동적 로딩(`LoadLibraryExW` / `dlopen`) + OS 네이티브 경량 스플래시.
- **D-18**: (A) 별도 OS 뷰포트 창(`show_viewport_immediate`) + 단일 「기본 글꼴(`font_family`)」 설정(시스템 폰트 메타데이터 경량 스캔 + 선택 파일 1종 온디맨드 로드).
- **D-19**: (A) 현재 사용자 레지스트리(`HKCU\Software\Classes`) 기반 `.md` 연결 등록 + 공식 Windows 기본 앱 선택 안내 연동(관리자 권한 불필요).
- **D-20**: (A) 자체 작성 MIT `assets/syntaxes/sql.sublime-syntax` 내장 + 표준 SQL·주요 방언 및 Markdown 코드 블록 별칭 지원.

### 작업 내용
1. **`mdx-app` 동적 라이브러리 전환 (`12.1`)**:
   - `crates/mdx-app/Cargo.toml`: `crate-type = ["cdylib", "rlib"]` 설정(Windows `mdx_app.dll`, Linux `libmdx_app.so`, 단위/통합 테스트용 `rlib`).
   - `crates/mdx-app/src/lib.rs`: 기존 `main.rs` 이관 + `#[unsafe(no_mangle)] pub extern "C" fn mdx_entry(on_gui_ready: Option<SplashCloseCallback>) -> i32` C ABI 진입점(`catch_unwind` 보호) 및 본체 창 준비 완료 시 스플래시 종료 콜백 1회 호출(`OnceSplashCloser`) 연결.
2. **초경량 런처 `mdx-launcher` 및 네이티브 스플래시 (`12.2`, `12.3`, `12.4`)**:
   - `crates/mdx-launcher`: 외부 의존성 0개(`std` + OS FFI만 사용), Windows 아이콘/버전 리소스 `build.rs` 이관.
   - `loader.rs`: 실행 파일 동일 경로(`current_exe().parent()`) 기준 `LoadLibraryExW` / `dlopen` 명시적 로드 및 `mdx_entry` 심볼 조회, 누락/오류 시 콘솔 및 Windows GUI 오류 메시지 상자 안내.
   - `splash.rs`: GUI 모드에서 라이브러리 로딩 시작 전에 즉시 띄우는 보더리스 스플래시 창(Windows Win32 GDI 카드+로고, Linux `libX11.so.6` 런타임 `dlopen` 폴백), CLI/헤드리스 인자 실행 시 생략.
3. **배포 스크립트 갱신 (`12.5` 선행)**:
   - `scripts/dist.bat`, `scripts/dist.sh`: `-p mdx-launcher -p mdx-app -p mdx-mcp` 빌드 후 실행 파일과 동일 폴더에 `mdx_app.dll` / `libmdx_app.so` 함께 패키징하도록 수정.

### 변경 파일
- `Cargo.toml`
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/lib.rs` (기존 `src/main.rs`, `build.rs` 제거)
- `crates/mdx-launcher/{Cargo.toml,build.rs}`, `crates/mdx-launcher/src/{main.rs,loader.rs,splash.rs}`
- `scripts/{dist.bat,dist.sh}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **85개 통과, 실패 0** (`mdx-launcher` 경로 해석 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- 런타임 동적 로딩 스모크 테스트: `mdx.exe --version`, `mdx.exe --info AGENTS.md`, `mdx.exe --measure-mem 0.5` (`renderer=glow private_mb=104.96 working_set_mb=100.02`) 정상 통과.

### 인수인계 사항
- `12.5` 의 최종 `dist` 프로파일 빌드·용량 실측·zip 배포 검증은 Phase 13~15 및 언어 선택 창 점검 완료 후 일괄 검증한다.
- 다음 작업 단위: **Phase 13 (별도 설정 창 OS 뷰포트 전환 및 기본 글꼴 설정)**.

---

## 2026-12-06 — 추가 요구사항 4건 분석 및 계획 수립 (Phase 12 ~ Phase 15)

### 작업 내용
1. **`AGENTS.md`, `PLAN.md`, `HISTORY.md` 및 현행 코드베이스 점검 (`12.0`)**:
   - 현행 단일 바이너리(`crates/mdx-app`), 내부 플로팅 설정 창(`app.rs`), 글꼴 로더(`fonts.rs`, `config.rs`), 배포 스크립트(`scripts/dist.bat`, `scripts/dist.sh`), 문법 강조(`mdx-syntax`, `mdx-core::language`) 구조를 확인하여 추가 요구사항 4건의 설계 및 단계별 계획을 수립.
2. **`PLAN.md` 갱신**:
   - §1 목표 요약 표, §2 아키텍처(설계 원칙 7, `mdx-launcher` + `mdx-app` `cdylib` 의존 구조, 디렉터리 구조, 기술 스택), §5 위험 요소와 대응에 신규 설계 반영.
   - §3 단계별 계획에 **Phase 12**(주 구현 동적 라이브러리 분리 및 로딩 스플래시), **Phase 13**(별도 설정 창 전환 및 기본 글꼴 설정), **Phase 14**(Windows 전용 `.md` 기본 프로그램 등록), **Phase 15**(SQL 문법 강조 지원) 세부 체크리스트 추가 (`12.0` 완료 체크).
3. **`HISTORY.md` 갱신**:
   - 최상단 「결정 필요 사항 (미결)」 절에 `D-17` ~ `D-20` 과 각각의 추천안 정리.

### 변경 파일
- `PLAN.md`
- `HISTORY.md`

### 검증
- `PLAN.md` 의 단계별 번호, 크레이트 구성, 위험 요소 대응 및 `HISTORY.md` 의 최신순 기록/결정 사항 작성 규칙 준수 확인.

### 인수인계 사항
- 사용자에게 **결정 필요 사항 `D-17` ~ `D-20` (추천안 A)** 확정 여부를 확인받은 뒤 `⏸` 표시를 해제하고 **Phase 12 → Phase 13 → Phase 14 → Phase 15** 순서로 구현 및 검증을 진행하면 된다.
- Phase 12 구현 시 주의점:
  - 임포트 라이브러리 정적 링크가 아닌 런타임 명시적 동적 로딩(`LoadLibraryExW` / `dlopen`)을 써야 스플래시 이미지가 라이브러리 로딩 **중**에 즉시 표시된다.
  - `mdx-app` 은 단위/통합 테스트 유지를 위해 `crate-type = ["cdylib", "rlib"]` 로 구성하고, `mdx-launcher`(`[[bin]] name = "mdx"`)는 `mdx-app` 을 Cargo 의존성에 넣지 않아야 실행 파일 용량이 수백 KB로 유지된다.
  - `scripts/dist.bat`, `scripts/dist.sh`, `.github/workflows/ci.yml` 모두 실행 파일과 동일 폴더에 `mdx_app.dll` / `libmdx_app.so` 가 위치하도록 함께 갱신해야 한다.

---

## 2026-12-06 — 배포 패키지(Windows x64/ARM64), 라이선스·리소스·CI 및 사용자 설명서 완성 (Phase 11)

### 작업 내용
1. **라이선스 및 제3자 고지 (`11.5`)**:
   - MIT `LICENSE` 추가.
   - `scripts/gen_notices.ps1` (`cargo metadata --format-version 1`) 작성 및 `THIRD_PARTY_NOTICES.md` 생성(Visual Studio Code MIT 고지 + 520개 의존 크레이트 목록; 필수 GPL/LGPL 크레이트 없음 확인).
2. **실행 파일 리소스 및 데스크톱 메타데이터 (`11.6`)**:
   - `crates/mdx-app/build.rs`: Windows 대상 빌드 시 32x32 아이콘(`mdx.ico`) + `VERSIONINFO` 리소스 자동 생성 및 `rc.exe` 링크 연결.
   - `assets/mdx.desktop`: Linux 데스크톱 엔트리 추가, `scripts/dist.sh` / `scripts/dist.bat` 가 `docs/` 및 `.desktop` 도 함께 패키징하도록 갱신.
3. **CI 및 문서 (`11.3`, `11.7`, `11.8`)**:
   - `.github/workflows/ci.yml`: Windows x64, Windows ARM64, Linux x86-64 (GUI/CUPS 패키지 설치 포함), Linux ARM64 → Windows ARM64 (`cargo-xwin`) 워크플로 작성.
   - `docs/USER_GUIDE.md` 작성 및 `README.md` 를 현재 구현 사양에 맞게 최신화.

### 변경 파일
- `LICENSE`, `THIRD_PARTY_NOTICES.md`, `README.md`
- `crates/mdx-app/build.rs`, `assets/mdx.desktop`
- `scripts/{dist.bat,dist.sh,gen_notices.ps1}`
- `.github/workflows/ci.yml`
- `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **84개 통과, 실패 0**.
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: Linux 조건부 컴파일 경로 포함 경고 0, 오류 0.
- `scripts\dist.bat x64`: `dist\mdx-0.1.0-windows-x86_64.zip` (`12,538,230` B) 생성 확인.
- `scripts\dist.bat arm64`: `dist\mdx-0.1.0-windows-arm64.zip` (`11,330,959` B) 교차 빌드 생성 확인 (`11.2`).
- 릴리스(`dist` 프로파일) 메모리 실측:
  - `--measure-mem 1.5`: `renderer=glow private_mb=109.81 working_set_mb=110.57`
  - `--bench-large 1024` (1GB, 13,421,774줄): `elapsed_s=8.15 peak_private_mb=35.57 peak_working_set_mb=41.75` (512MB 이내).
- 미실행 항목 안내: `11.3`(실제 Linux 환경 링크/실행) 은 로컬 WSL VM 기동 타임아웃(`CreateVm ERROR_TIMEOUT`)으로, `11.4`(실제 Linux ARM64 호스트 `cargo-xwin`) 는 해당 호스트 미보유로 미실행(`.github/workflows/ci.yml` 에서 실행되도록 구성함).

### 인수인계 사항
- 로컬 Windows 환경에서 검증 가능한 모든 Phase(0~10 전체, Phase 11 중 `11.1`, `11.2`, `11.5`~`11.8`) 완료. 원격 저장소 푸시 시 `.github/workflows/ci.yml` 에서 `11.3` / `11.4` 자동 검증을 확인하면 됨.

## 2026-12-06 — 선언형·WASM 코드 확장 런타임 및 확장 관리 UI 구현 (Phase 10)

### 작업 내용
1. **`mdx-core::language` 동적 언어 오버레이 (`10.2`)**:
   - `set_custom_languages`, `all_languages` 및 인터닝 캐시를 추가해 확장 확언(언어 ID/확장자/파일명)이 파일 열기·언어 선택 창에 즉시 반영되도록 구성.
2. **`mdx-ext-host` WASM 런타임 및 선언형 로더 (`10.2`, `10.3`, `10.4`)**:
   - `wasm_runtime.rs`: 순수 Rust `wasmi 2.0.5` (`portable-dispatch`, `validate`) 기반 샌드박스 호스트 구현. `"mdx"` 호스트 ABI(`mdx_notify`, `mdx_log`, `mdx_get_text_len`, `mdx_get_text`, `mdx_replace_range`, `mdx_get_command`, `mdx_get_args`, `mdx_set_result`, `mdx_execute_command`) 제공 (`wasmi` 2.0.5 `Caller::get_export` 이슈 우회를 위해 인스턴스 생성 직후 `guest_memory` 핸들 직접 보관).
   - 메모리·실행 시간 제한: 모듈별 `MAX_EXT_MEMORY_BYTES` (8MB), 전체 `BudgetKind::Extensions` (32MB) 예약, 명령당 `MAX_EXT_FUEL` (5,000,000 명령어) 연료 제한.
   - `lib.rs`: `discover_all` 및 `load_contributions` 로 언어/문법(`.sublime-syntax`)/테마(TOML)/단축키/WASM 모듈 로드 및 경로 탈출(`..`) 차단.
3. **`mdx-app` 확장 UI 및 적용 (`ext_ui.rs`, `app.rs`, `state.rs`, `main.rs`, `10.2`, `10.5`)**:
   - 문법 강조(`SyntaxEngine::register_custom_syntax`), 확장 커스텀 테마(`AppConfig::custom_theme`), 확장/사용자 단축키 매칭(`match_custom_shortcut`), WASM 커맨드 `CommandRegistry` 동적 등록/해제(MCP 노출 자동 연동), 사이드바 확장 관리 패널(사용/사용 안 함 토글, 다시 불러오기, 메모리 예산 표시, 오류 보고) 연결.
4. **가이드 및 예제 (`10.6`)**:
   - `docs/EXTENSIONS.md` 확장 개발 가이드 작성.
   - `extensions/example-wasm-wordcount/` (`extension.toml`, `wordcount.wat`, `wordcount.wasm`) WASM 코드 확장 예제 추가.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`wasmi 2`, dev-dep `wat 1`)
- `crates/mdx-core/src/language.rs`
- `crates/mdx-ext-host/Cargo.toml`, `crates/mdx-ext-host/src/{lib.rs,wasm_runtime.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,ext_ui.rs}`
- `extensions/example-wasm-wordcount/{extension.toml,wordcount.wat,wordcount.wasm}`
- `docs/EXTENSIONS.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **84개 통과, 실패 0** (`mdx-ext-host` WASM 호스트 API/연료 제한 테스트 + `mdx-app` 선언형/WASM 예제 실행/비활성화 통합 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 11 (배포 및 품질 — MIT `LICENSE`, `THIRD_PARTY_NOTICES.md` 갱신, Windows 아이콘/버전 리소스 및 Linux `.desktop`, CI 워크플로, 사용자 설명서, `dist.bat` / `dist.sh` 배포 및 크로스 빌드 검증)**.

## 2026-12-06 — 로컬 MCP stdio 서버·헤드리스 모드·리소스 및 파괴적 커맨드 확인 구현 (Phase 9)

### 작업 내용
1. **`mdx-mcp` stdio JSON-RPC 2.0 서버 (`9.3`, `9.5`, `9.6`)**:
   - `McpSession`: `initialize` (`2024-11-05`), `ping`, `notifications/*` 무응답 처리, `tools/list`, `tools/call` (sanitize 이름 → 원본 커맨드 ID 역매핑), `resources/list`, `resources/read` 구현.
   - `IpcBackend`: 실행 중인 `mdx` 의 사용자 전용 로컬 IPC(`mdx_core::ipc`, `MDX_IPC_ENDPOINT` 격리 테스트 지원) 로 중계하며, 미실행 시 `mcp_auto_launch` / `--headless` 에 따라 GUI 자동 실행 후 실패 시 `mdx --headless-mcp` 폴백 또는 직접 헤드리스 자식 프로세스 기동·종료.
2. **`mdx-app` MCP 연동·헤드리스·확인 모달 (`9.2`, `9.4`, `9.5`, `9.6`, `9.7`)**:
   - `state.rs`: 모든 MCP 노출 커맨드에 JSON `args_schema` 점검·보완(`edit.find`, `edit.replace` 포함) 및 검증 테스트 추가. 열린 문서 본문 리소스(`mdx://tab/{id}`, 대용량 2MB 상한) + `mdx://workspace/info` 제공.
   - `app.rs`: `mcp.listResources` / `mcp.readResource` IPC 핸들러, `mcp_confirm_destructive` 활성화 시 파괴적 커맨드 실행 전 확인 모달("실행 허용 / 거부") 및 설정 UI 토글 추가.
   - `main.rs`: `mdx --headless-mcp` 모드 구현(대화상자가 필요한 커맨드만 거부, 파일/검색/Git/편집/PDF 등 UI 불필요 커맨드 직접 처리).
3. **문서 (`9.8`)**:
   - `docs/MCP_SETUP.md`: Claude Desktop, VS Code, Cursor 설정 예시, `--headless` 사용법, 리소스/도구 점검표 작성.

### 변경 파일
- `crates/mdx-core/src/ipc.rs`
- `crates/mdx-mcp/Cargo.toml`, `crates/mdx-mcp/src/{lib.rs,main.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs}`
- `docs/MCP_SETUP.md`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **80개 통과, 실패 0** (`mdx-mcp` JSON-RPC/IPC 왕복 4개 + `mdx-app` MCP 스키마/리소스 검사 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- 실제 프로세스 스모크 테스트: `mdx-mcp.exe --headless` 가 `mdx.exe --headless-mcp` 를 기동해 `initialize` → `tools/list` → `resources/list` 응답 정상 확인.

### 인수인계 사항
- 다음 작업 단위: **Phase 10 (확장 기능 — 선언형 기여(언어·문법·테마·단축키) 적용, `wasmi` WASM 코드 확장 런타임 및 호스트 API, Extensions 예산/연료 제한, 확장 관리 UI, 개발 가이드 및 예제)**.

## 2026-12-06 — Git 소스 제어, Diff·헝크 스테이징, 기록 비교 및 Blame 구현 (Phase 8)

### 작업 내용
1. **`mdx-core` 커맨드 확장**:
   - `command::ids` 에 `git.stageAll`, `git.unstageAll`, `git.stageHunk`, `git.revertHunk`, `git.renameBranch`, `git.deleteBranch`, `git.sync`, `git.stashApply`, `git.stashPop`, `git.stashDrop`, `git.fileHistory`, `git.compareCommit`, `git.blame`, `git.resolveConflict`, `git.init`, `git.clone` ID 추가.
2. **`mdx-git` 핵심 기능 구현 (`8.2` ~ `8.16`)**:
   - `cli.rs`: Git 버전 검사(`MIN_GIT_VERSION = 2.25.0`, 미설치/구버전 오류 처리), `run_with_stdin` (`git apply` 파이프 전달), 파일/폴더 기준 저장소 루트·`.git` 경로(`--absolute-git-dir`) 탐색.
   - `diff.rs`: `parse_unified_diff`, 나란히(Side-by-Side) 정렬(`to_side_by_side`), 편집기 여백 변경 표시 계산(`gutter_marks_from_diff`), 단일 헝크 및 선택 줄 범위 패치 생성(`build_hunk_patch`, `build_selection_patch`).
   - `ops.rs`: 스테이징/취소/버리기, 커밋(amend·stageAll), 브랜치 관리(목록/체크아웃/생성/이름변경/삭제), 원격 작업(fetch/pull/push/sync), 스태시(저장/적용/꺼내기/삭제), 커밋·파일 기록 + 선택 버전 비교(`diff_commit_against_working` / `diff_commit_against_parent` / `diff_between_commits` / `show_file_at_commit`), Blame(`git blame --line-porcelain`), `init`/`clone`, 병합 충돌 블록 탐지 및 수락(`Current`/`Incoming`/`Both`).
3. **`mdx-app` UI 및 감시 연동 (`git_ui.rs`, `app.rs`, `state.rs`)**:
   - 사이드바 Git 패널(변경/브랜치/스태시/기록 하위 탭), 상태 표시줄 브랜치·ahead/behind 배지, `.git/index`/`HEAD` 변경 감시 디바운스(300ms), 편집기 여백 변경 줄 표시(Windows `\\?\` 접두사 정규화 포함), 병합 충돌 상단 배너, 나란히/인라인 Diff·선택 줄 패치 적용 모달, Blame 모달, 설정의 자동 fetch 주기 연결.
   - 전체 Git 커맨드를 `CommandRegistry<AppState>` 에 등록 (팔레트/MCP 공용).

### 변경 파일
- `crates/mdx-core/src/command.rs`
- `crates/mdx-git/Cargo.toml`, `crates/mdx-git/src/{lib.rs,cli.rs,diff.rs,ops.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,git_ui.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **78개 통과, 실패 0** (`mdx-git` Diff/선택 패치/충돌 해결/임시 저장소 종단 테스트 8개 + `mdx-app` Git 커맨드·여백 마크·버전 비교·Blame 통합 테스트 `git_commands_handle_status_commit_history_compare_and_conflict` 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 9 (로컬 MCP 서버 — `mdx-mcp` stdio JSON-RPC 서버, `initialize`/`tools/list`/`tools/call`/`resources/list`/`resources/read`, 미실행 시 자동 실행/헤드리스 폴백, 파괴적 커맨드 확인 옵션, 클라이언트 설정 문서)**.

## 2026-12-06 — A4 인쇄 미리보기, PDF 내보내기 및 OS 프린터 출력 구현 (Phase 7)

### 작업 내용
1. **`mdx-print` 확장 (`7.4`, `7.5`, `7.6`)**:
   - `scene.rs`: 페이지별 벡터/텍스트/래스터 이미지 그리기 명령(`PrintColor`, `PrintDrawCmd`, `PrintPage`) 정의.
   - `pdf.rs`: `PdfPrintBackend` (`krilla 0.8`) 구현 — 시스템 한글/고정폭 폰트 탐색 임베드 및 A4 `PageSettings` 기준 PDF 파일/바이트 생성(`export_to_file`).
   - `printer.rs`: Windows (`PrintDlgW` + GDI `StartDocW`/`StretchDIBits`/`TextOutW` + `winspool`) 및 Linux CUPS (`lpstat`/`lp` 임시 PDF 스풀) 백엔드 구현.
2. **`mdx-app` 인쇄 브리지 및 UI (`7.2`, `7.3`, `7.7`)**:
   - `print_bridge.rs`: `build_print_pages` 로 A4 본문 폭 재-레이아웃 → `paginate` 페이지 분할 → `PrintPage` 생성. 어두운 테마 사용 중에도 항상 `Theme::builtin_light()` 및 `DiagramTheme::Light`(흰 바탕/어두운 잉크) 적용.
   - `show_print_preview_modal`: 페이지 경계·여백·자동 삽입 공백 미리보기, 페이지 이동, PDF 내보내기, 프린터 인쇄 버튼 연결.
   - `app.rs` / `state.rs`: `markdown.print` (`Ctrl+P`), `markdown.exportPdf` 커맨드 및 파일 메뉴 등록.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`krilla 0.8` 추가)
- `crates/mdx-print/Cargo.toml`, `crates/mdx-print/src/{lib.rs,scene.rs,pdf.rs,printer.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,print_bridge.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **73개 통과, 실패 0** (`mdx-print` A4 PDF 생성 테스트 11개 + `mdx-app` 다중 페이지 분할/Mermaid/PDF 내보내기 통합 테스트 `builds_multipage_a4_and_exports_pdf` 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- 비고: 물리/가상 프린터 다이얼로그(Windows GDI `PrintDlgW`) 및 Linux CUPS `lp` 실행 경로는 컴파일 검증 완료 (헤드리스 테스트 환경에서는 PDF 생성 경로까지 자동 검증).

### 인수인계 사항
- 다음 작업 단위: **Phase 8 (Git — VS Code 벤치마킹 기반 소스 제어, Diff, 에디터 여백 변경 줄, 헝크 스테이징, 브랜치/원격/스태시, 병합 충돌 해결, 커밋/파일 기록 및 비교, Blame, init/clone, 버전 체크)**.

## 2026-12-06 — 순수 Rust Mermaid 도표 렌더링 및 캐시 구현 (Phase 6)

### 렌더러 크레이트 평가 (6.1)
| 후보 | 버전/라이선스 | 지원 도표 | 장점 | 비고 |
|---|---|---|---|---|
| **`mermaid-rs-renderer`** (채택) | `0.3.1` / MIT | flowchart, sequence, class, state, er, pie, xychart, quadrant, gantt, timeline, journey, mindmap, gitGraph 등 | 순수 Rust, `default-features = false` 시 불필요한 CLI/중복 의존성 제외 가능, 경량·빠른 SVG 생성, 테마 색상 커스터마이즈 지원 | `resvg 0.50` 과 조합해 화면 래스터/PDF 벡터 공용 사용 |
| `merman` | `0.12.0` / MIT OR Apache-2.0 | parity 지향 다수 | 기능 범위 넓음 | 41개 피처/대형 의존 트리, 빌드/크기 부담 |
| `mmdflux` | `2.6.1` / MIT | flowchart 등 중심 | ASCII/SVG 출력 | 지원 도표 범위가 `mermaid-rs-renderer` 대비 좁음 |

→ **`mermaid-rs-renderer` (`default-features = false`) + `resvg 0.50`** 채택.

### 작업 내용
1. **`mdx-mermaid` (`6.2` ~ `6.5`)**:
   - `PureRustMermaidRenderer` (`DiagramRenderer` 트레이트 구현): SVG 생성 및 한글 시스템 폰트 폴백 지정, `DiagramTheme::Light` / `Dark` 색상표 적용.
   - `rasterize_svg`: 공유 `OnceLock<usvg::fontdb::Database>` + `resvg 0.50` 로 슈퍼샘플링 래스터화(최대 변 2400px 제한).
   - `MermaidCache`: `(원문 해시, 테마, 양자화 폭)` 키 기반 LRU 캐시, `BudgetKind::Mermaid` (32MB) 예산 준수.
2. **`mdx-app` 문서 모드 연결**:
   - `markdown_view.rs` 에서 `LayoutItem::Mermaid` 블록을 캐시된 텍스처로 렌더링, 문법 오류/미지원 도표는 원문 코드 블록 + 오류 메시지 표시.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`mermaid-rs-renderer`, `resvg` 추가)
- `crates/mdx-mermaid/Cargo.toml`, `crates/mdx-mermaid/src/lib.rs`
- `crates/mdx-app/src/{state.rs,app.rs,markdown_view.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **71개 통과, 실패 0** (`mdx-mermaid` flowchart/sequence SVG+래스터, 테마, 오류 폴백 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- `CachedMermaid.svg` 를 보관하고 있으므로 Phase 7 PDF 출력에서도 벡터 또는 고해상도 이미지로 재사용 가능하다.
- 다음 작업 단위: **Phase 7 (`mdx-print`: A4 본문 폭 배치 변환, 인쇄 미리보기, PDF 내보내기, Windows GDI 인쇄, Linux CUPS `lp`, 인쇄용 흰 바탕 테마)**.

---

## 2026-12-06 — Markdown 문서 모드 및 공용 배치 엔진 구현 (Phase 5)

### 작업 내용
1. **`mdx_markdown::ast` (`5.2`)**:
   - `pulldown-cmark 0.13` 으로 CommonMark + GFM(표, 작업 목록, 취소선, 자동 링크, 각주) + YAML/Plus front matter 숨김 + 제한된 안전 HTML(`<br>`, `<img>`, `<details>/<summary>`, `<sub>/<sup>`, `<kbd>`) 파싱.
2. **`mdx_markdown::layout` (`5.3`, `5.4`)**:
   - 화면/A4 인쇄 공용 문서 배치 엔진(`layout_markdown`): 한글 음절/영문 단어 단위 줄 나눔(`wrap_runs`), 제목 앵커 슬러그, 목록/인용/표/수평선/각주, 코드 블록 문법 강조(`mdx-syntax`), `to_block_metrics()` 변환.
   - `ImageCache`: 로컬 이미지를 표시 폭 이하로 축소 디코딩하고 `BudgetKind::DocumentRender`(64MB) LRU 예산 내에서 캐싱. 원격 이미지(`http`/`https`)는 D-16 에 따라 기본 차단.
3. **`mdx-app` 문서 모드 UI (`5.1`, `5.5` ~ `5.8`)**:
   - 우측 상단 「문서 / 텍스트」 탭 UI(md 파일은 문서 모드로 시작), `PieceTable::generation()` 기반 즉시 재파싱·재배치.
   - 편집 불가(읽기 전용) + `Label::selectable(true)` 로 텍스트 선택/복사, 밝은/어두운 테마 색상 연동.
   - 외부 링크(`http`/`https`/`mailto` → 시스템 브라우저), 상대 경로 `.md` 링크(에디터 탭 열기), `#앵커` 스크롤 이동 구현.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`pulldown-cmark`, `image` 추가)
- `crates/mdx-markdown/Cargo.toml`, `crates/mdx-markdown/src/{lib.rs,ast.rs,layout.rs}`
- `crates/mdx-core/src/buffer.rs` (`generation()` 추가)
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/{main.rs,platform.rs,document.rs,state.rs,app.rs,markdown_view.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **69개 통과, 실패 0** (`mdx-markdown` 파싱/한글 줄바꿈/이미지 축소 예산 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 6 (`mdx-mermaid`: 순수 Rust Mermaid 렌더러 후보 평가 → SVG 생성 + `resvg` 래스터화 + `BudgetKind::Mermaid` 캐시 + 오류 폴백 + 테마 색상)**.

---

## 2026-12-06 — syntect 문법 강조, 추가 언어 정의 및 지연 로딩 완료 (Phase 4)

### 작업 내용
1. **`mdx-syntax` (`4.1`, `4.3`, `4.4`, `4.6`)**:
   - `syntect 5.3` (`default-fancy`, 순수 Rust `fancy-regex`) 연결 및 `map_scope_stack` (VS Code 테마 기준 17종 `TokenKind` 매핑).
   - `SyntaxEngine`: 언어별 지연 로딩(사용하지 않는 문법은 컴파일하지 않음) + 확장 기능의 `.sublime-syntax` 동적 등록(`register_custom_syntax`) 지원.
   - `DocumentHighlighter`: `CHECKPOINT_INTERVAL_LINES`(256줄) 체크포인트, 편집 시 `invalidate_from` 으로 이후 줄만 재계산, `BudgetKind::Highlight`(32MB) LRU 캐시, `HIGHLIGHT_FULL_FILE_LIMIT_BYTES`(8MB) / `MAX_HIGHLIGHT_LINE_BYTES`(20,000B) 제한 준수.
2. **추가 문법 정의 (`4.2`)**:
   - `assets/syntaxes/` 에 MIT 라이선스로 자체 작성한 `.sublime-syntax` 6종(TypeScript, TOML, Kotlin, Dockerfile, PowerShell, INI/Properties) 내장.
3. **`mdx-app` 연결 (`4.5`)**:
   - `DocumentTab::highlighter` 와 `editor_widget` 의 `LayoutJob` 스팬 렌더링 연결, 상태 표시줄 언어 클릭 시 `VIEW_SET_LANGUAGE` 로 즉시 문법 전환.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`syntect` 추가)
- `assets/syntaxes/{typescript,toml,kotlin,dockerfile,powershell,ini}.sublime-syntax`
- `crates/mdx-syntax/Cargo.toml`, `crates/mdx-syntax/src/lib.rs`
- `crates/mdx-app/src/{document.rs,state.rs,editor_widget.rs,app.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **66개 통과, 실패 0** (`mdx-syntax` 지연 로딩·추가 문법 6종·체크포인트 무효화 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 5 (`mdx-markdown`: `pulldown-cmark` 파싱, 문서 배치 모델, 한글 줄 나눔/표/목록/인용/코드블록/작업목록/각주, 로컬 이미지, 링크 이동, 선택/복사, 문서/텍스트 탭 전환)**.

---

## 2026-12-06 — 대용량 파일 블록 캐시, 스트리밍 변환·저장·검색 및 1GB 회귀 검증 (Phase 3)

### 작업 내용
1. **`mdx_core::large_file` (`3.1` ~ `3.5`)**:
   - `BlockCachedSource`: 위치 지정 읽기(`seek_read` / `read_at`) + 256KB LRU 블록 캐시(`BudgetKind::LargeFileBlocks` 32MB 예산 준수) + 외부 파일 수정 감지(`validate_unchanged` → `SourceChanged`).
   - 백그라운드 스레드 `SparseLineBuilder` 로 희소 줄 인덱스(256줄 간격)를 비동기 구축, 완료 전 상태 표시줄 `"줄 수 계산 중…"` 표시 후 자동 갱신(`sync_background_index`).
   - `stream_decode_to_temp_utf8`: 비 UTF-8 대용량 파일을 열 때 임시 UTF-8 파일로 스트리밍 변환(`Drop` 시 정리).
   - `stream_save_piece_table`: 피스 테이블을 스트리밍으로 대상 캐릭터셋 인코딩 → 임시 파일 → 원자적 교체(Windows 잠금 재시도 포함).
   - `stream_find_in_buffer`: 8KB 겹침 창(overlap)으로 256KB 단위 대용량 파일 스트리밍 검색.
2. **긴 줄 가로 가상화 (`3.6`)**:
   - `PieceTable::read_line_window` 및 `editor_widget.rs` 의 8KB 가로 창 가상화로 수 MB 한 줄 파일에서도 화면에 보이는 창만 디코딩/레이아웃.
3. **1GB 메모리 회귀 측정 도구 (`3.7`)**:
   - `mdx --bench-large [MB]` 추가 (임시 1024MB 한글+영문 파일 생성 → 열기 → 1,342만 줄 인덱싱 → 스크롤 → 편집 → 스트리밍 찾기 → 스트리밍 저장).

### 메모리 회귀 실측 (`mdx --bench-large 1024`, Windows x64)
- `open`: Private 2.05 MB / WorkingSet 8.17 MB
- `indexed` (13,421,774줄): Private 3.05 MB / WorkingSet 9.19 MB
- `scroll`: Private 4.59 MB / WorkingSet 10.79 MB
- `edit_and_find`: Private 35.46 MB / WorkingSet 41.93 MB
- `stream_save`: Private 35.46 MB / WorkingSet 41.99 MB
- 전체 소요 6.99초, **최대 Private 35.46 MB / WorkingSet 41.99 MB** (glow GUI 기본 106 MB 와 합산해도 ~142 MB 로 512 MB 상한 대비 여유).

### 변경 파일
- `crates/mdx-core/src/{lib.rs,buffer.rs,large_file.rs}`
- `crates/mdx-app/src/{document.rs,state.rs,app.rs,editor_widget.rs,main.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **63개 통과, 실패 0** (`large_file` LRU/인덱싱/EUC-KR 스트리밍 테스트 2건 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo run -p mdx-app -- --bench-large 1024`: 512MB 이하 통과.

### 인수인계 사항
- 다음 작업 단위: **Phase 4 (`mdx-syntax`: `syntect` 연결, 추가 문법 정의, 체크포인트 기반 증분 강조, 캐시 예산, 언어 수동 지정, 지연 로딩)**.

---

## 2026-12-06 — 기본 텍스트 편집기 GUI 및 캐릭터셋·줄바꿈 지원 완료 (Phase 1 & Phase 2)

### 작업 내용
1. **가상화 편집기 위젯 & 한글 IME (`editor_widget.rs`)**:
   - `ScrollArea::vertical().show_viewport` 로 화면에 보이는 줄만 `PieceTable::read_line` 으로 읽어 렌더링하고, 좌측 줄 번호 영역(`gutter`)은 가로 스크롤에 고정.
   - 마우스 클릭/드래그/더블클릭(단어)/트리플클릭(줄), 키보드 이동/선택, `Tab`/`Shift+Tab` 들여쓰기, 복사/잘라내기/붙여넣기, 검색 일치 강조.
   - `egui::ImeEvent::Preedit`/`Commit` 및 `IMEOutput::cursor_rect` 로 한글 조합 밑줄과 후보 창 위치 지정 구현.
2. **문서/앱 상태·커맨드·UI (`document.rs`, `state.rs`, `app.rs`, `fonts.rs`)**:
   - 새 파일/열기/원자적 저장(임시 파일 쓰기 + 동기화 + 교체), 다중 탭 및 미저장 경고 모달, 단축키(부록 A, `Ctrl+K O` 코드 포함), 커맨드 팔레트(`Ctrl+Shift+P`), 찾기/바꾸기/줄로 이동, 지연 로딩 파일 트리 사이드바, 폴더 내 전체 검색 사이드바, 공백 정리 도구 4종.
   - 밝은/어두운 테마 전환 및 OS 테마 연동, 폰트 로딩(`Consolas` + 사용자/번들 폰트 + `SystemFontProvider`), 다국어 리소스(`ko`/`en`), 설정 창 + 휴대용 모드(`mdx.portable`), `notify` 외부 파일 변경 감지 배너, 단일 인스턴스 IPC(`app.openPaths`).
3. **Phase 2 캐릭터셋 및 줄바꿈 UI**:
   - 상태 표시줄 캐릭터셋 클릭/메뉴를 통한 「다른 캐릭터셋으로 다시 열기」(수정 중 경고 배너) 및 「캐릭터셋 지정 저장」(표현 불가 문자 줄/열 안내 후 `'?'` 치환 또는 취소 선택).
   - U+FFFD 디코딩 손실 알림 배너, `GetUserDefaultLocaleName` / `LC_ALL`/`LANG` 기반 `region_hint`, 상태 표시줄 클릭/커맨드 줄바꿈 변환(LF ↔ CRLF).

### 변경 파일
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/{main.rs,platform.rs,fonts.rs,document.rs,editor_widget.rs,state.rs,app.rs}`
- `crates/mdx-markdown/src/lib.rs`, `crates/mdx-core/src/{encoding.rs,lines.rs,ipc.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **61개 통과, 실패 0** (`mdx-app` 커맨드 통합 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo run -p mdx-app -- --info AGENTS.md`: 정상 출력 확인.
- `cargo run -p mdx-app -- --measure-mem 1.0`: `renderer=glow private_mb=106.14 working_set_mb=101.90`.

### 인수인계 사항
- `EditorDrawOptions::highlight_line` 과 `gutter_mark` 콜백이 준비되어 있으므로 Phase 4(syntect) 와 Phase 8(Git 변경 표시)에서 위젯을 수정하지 않고 바로 연결 가능하다.
- 다음 작업 단위: **Phase 3 (대용량 파일: 블록 캐시 `BlockCachedSource`, 희소 줄 인덱스 백그라운드 계산, 비 UTF-8 임시 변환, 스트리밍 저장/찾기, 긴 줄 가로 가상화, 1GB 메모리 회귀 측정)**.

---

## 2026-12-06 — 다국어 리소스, 설정/휴대용 모드, 검색, 로컬 IPC 코어 구현

### 작업 내용
1. `mdx_core::i18n`: `UiLanguage`(한국어/영어), `I18nCatalog`(내장 `assets/i18n/{ko,en}.toml` 파싱, 누락 키 폴백, 자리 표시자 포맷) 구현.
2. `mdx_core::config`: `AppConfig`(TOML 원자적 저장/불러오기), `AppPaths`(`mdx.portable` 감지 시 휴대용 모드 `mdx-data/`, 일반 모드 `%APPDATA%\MDX` / `~/.config/mdx`) 구현.
3. `mdx_core::search`: `SearchOptions`(대소문자 구분, 단어 단위, 정규식), `find_all_in_str`, `replace_all_in_str`, `search_folder`(이진 파일 및 `.git`/`target`/`node_modules` 제외) 구현.
4. `mdx_core::ipc`: Windows 명명 파이프(`CreateNamedPipeW` + `PIPE_REJECT_REMOTE_CLIENTS`) 및 Unix 도메인 소켓(`0600`) 기반 JSON-line IPC 서버/클라이언트 구현 (1.16 단일 인스턴스 및 Phase 9 MCP 공용).
5. `mdx_core::command::ids`: 공백 정리(`trimLineEnds`, `trimDocument`, `trimTrailingWhitespace`, `normalizeWhitespace`), 폴더 검색(`findInFiles`), 줄바꿈 변환, 사이드바/설정 커맨드 ID 추가.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`regex`, `rfd`, `notify` 추가)
- `crates/mdx-core/Cargo.toml`, `crates/mdx-app/Cargo.toml`
- `crates/mdx-core/src/{lib.rs,command.rs,theme.rs,i18n.rs,config.rs,search.rs,ipc.rs}`
- `HISTORY.md`

### 검증
- `cargo test -p mdx-core`: **36개 통과, 실패 0** (IPC 명명 파이프 왕복, 폴더 검색, 정규식 검색/치환, 휴대용 모드 설정, i18n 키 일치 검증 포함).

### 인수인계 사항
- 다음 작업 단위: `mdx-app` 에 커스텀 가상화 편집기 위젯, 한글 IME 조합/후보창 위치, 줄 번호, 상태 표시줄, 파일 열기/원자적 저장, 탭, 단축키/팔레트, 찾기/바꾸기, 테마, 파일 감시, 파일 트리 사이드바 연결 (Phase 1 완료).

---

## 2026-12-06 — GUI 프로토타입(glow/wgpu), 한글 IME 및 메모리 실측 (Phase 1.1)

### 작업 내용
1. `mdx-app`: `eframe 0.38` (`glow` + `wgpu` + `system_fonts`) 기반 GUI 창 프로토타입 구현.
   - 기본 렌더러로 `glow`(OpenGL)를 시도하고, 초기화 실패 시 `wgpu`(DX12/Vulkan)로 자동 전환(`--renderer glow|wgpu` 지정 가능).
   - 릴리스 빌드에서 `windows_subsystem = "windows"` 를 적용하고 `--info`/`--git-status`/`--measure-mem` 등 콘솔 명령 시 `AttachConsole(ATTACH_PARENT_PROCESS)` 로 부모 콘솔에 연결(`platform.rs`).
   - `egui::ImeEvent::Preedit` / `Commit` 이벤트 추적 및 `egui_system_font_provider` 를 통한 시스템 한글 폰트 폴백 확인.
   - `K32GetProcessMemoryInfo` (Windows `private_usage` / `working_set_size`) 및 `/proc/self/smaps_rollup` + `/proc/self/status` (Linux PSS / VmRSS) 기반 `--measure-mem` 실측 기능 추가.
2. `assets/i18n/ko.toml`, `assets/i18n/en.toml` UI 문자열 리소스 파일 초안 생성.

### 메모리 실측 결과 (Windows x64, debug 빌드, `--measure-mem 1.5`)
- **glow (OpenGL)**: `private_mb = 105.81 MB`, `working_set_mb = 120.99 MB` → 512MB 상한 및 128MB 기본 예산 이내로 적합.
- **wgpu (DX12/Vulkan)**: `private_mb = 423.34 MB`, `working_set_mb = 244.35 MB` → 디버그 빌드 기준 메모리 점유가 커서 기본값으로는 부적합하며, OpenGL 미지원 환경용 폴백으로만 유지하는 D-01 결정을 검증함. (릴리스 빌드는 Phase 3.7 에서 재측정 예정)

### 변경 파일
- `crates/mdx-app/src/main.rs`, `crates/mdx-app/src/platform.rs`
- `assets/i18n/ko.toml`, `assets/i18n/en.toml`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo run -p mdx-app -- --renderer glow --measure-mem 1.5` 정상 실행 및 종료 확인 (`glow`: 105.81 MB / 120.99 MB).
- `cargo run -p mdx-app -- --renderer wgpu --measure-mem 1.5` 정상 실행 및 종료 확인 (`wgpu`: 423.34 MB / 244.35 MB).

### 인수인계 사항
- **D-01 검증 완료**: `glow` 를 기본 렌더러로 유지한다.
- 다음 작업 단위: Phase 1 핵심 기반(`mdx-core` i18n/config/search + 커스텀 가상화 편집기 위젯 1.3~1.19) 구현.

---

## 2026-12-06 — 피스 테이블 버퍼 및 공백 정리 도구 구현 (Phase 1.2)

### 작업 내용
1. `mdx_core::buffer`: `TextSource` 추상화, `SparseLineIndex`/`SparseLineBuilder`(256줄 간격 체크포인트, `\r`/`\n`/`\r\n` 경계 처리), `InMemorySource`, `PieceTable`(`TextBuffer` 구현, 연속 타자 합치기, `BudgetKind::Undo` 기반 실행 취소/다시 실행 스택, 스트리밍 `write_to`) 구현 및 단위 테스트 4종 추가.
2. `mdx_core::text_ops`: 양 끝 공백 제거(`trim_line_ends`, `trim_document_ends`, `trim_trailing_whitespace`) 및 비정상 공백 문자 치환(`normalize_abnormal_whitespace`) 구현 및 단위 테스트 2종 추가.
3. 루트 `Cargo.toml` 에 `eframe 0.38` (`glow` + `wgpu` + `system_fonts`) / `egui 0.38` 추가 및 `rust-version = "1.95"`, `license = "MIT"` 반영 (`cargo check -p mdx-app` 통과).

### 변경 파일
- `Cargo.toml`, `Cargo.lock`
- `crates/mdx-app/Cargo.toml`
- `crates/mdx-core/src/buffer.rs`, `crates/mdx-core/src/text_ops.rs`, `crates/mdx-core/src/lib.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-core`: **30개 통과, 실패 0** (기존 24개 + 신규 6개).
- `cargo check -p mdx-app`: 경고 0, 정상 통과.

### 인수인계 사항
- `PieceTable` 은 `TextSource` 트레이트를 통해 Phase 3 `BlockCachedSource` 를 그대로 꽂을 수 있다.
- 다음 작업 단위: **Phase 1.1** (GUI 빈 창 + 한글 IME 검증 + 메모리 실측).

---

## 2026-12-06 — 결정 사항 D-01 ~ D-16 확정 및 추가 요구사항 반영 (Phase 0.10)

### 확정된 결정 (D-01 ~ D-16 + 기본값)
- **D-01 (GUI/렌더러)**: `egui/eframe` 채택, `glow`(OpenGL) 기본 + `wgpu`(DX12/Vulkan) 대체 지원.
- **D-02 (Markdown 렌더링)**: (A) 네이티브 렌더링(`pulldown-cmark` + 자체 배치 엔진, 화면/A4 인쇄 공용).
- **D-03 (Mermaid)**: (A) 순수 Rust Mermaid 렌더러 크레이트 평가 후 채택 + `resvg` 래스터화 / SVG 벡터 출력.
- **D-04 (인쇄)**: (A) 공통 A4 페이지 분할 → PDF 내보내기 + Windows GDI / Linux CUPS(`lp`).
- **D-05 (텍스트 버퍼/대용량)**: (A) 피스 테이블 + 2종 원본 저장소(`InMemory` ≤ 32MB, `BlockCached` > 32MB, 희소 줄 인덱스, 비 UTF-8 임시 UTF-8 스트리밍 변환).
- **D-06 (메모리 512MB 기준/강제)**: 측정 = Windows 개인 작업 집합 / Linux PSS, 강제 = (A) 내부 예산 관리(`BudgetTracker`) + 회귀 측정.
- **D-07 (문법 강조)**: (A) `syntect` (`fancy-regex`, 순수 Rust) + 추가 `.sublime-syntax` 정의(라이선스 확인).
- **D-08 (Git 연동)**: (A) 시스템 `git` CLI 호출, 사용자 credential helper 위임, `GIT_TERMINAL_PROMPT=0`, 로그인 UI 미지원.
- **D-09 (로컬 MCP)**: 에디터 로컬 IPC(Windows 명명 파이프 / Linux Unix 소켓) + `mdx-mcp` stdio 중계.
- **D-10 (써드파티 확장)**: (A) 선언형(`extension.toml`) + 코드형 WASM(`wasmi`).
- **D-11 (Linux ARM64 배포판 의미)**: (A) Linux ARM64 → Windows ARM64 교차 빌드(`cargo-xwin`).
- **D-12 (폰트)**: 시스템 한글/고정폭 폰트 우선 탐색 + OFL 한글 고정폭 폰트 대체 체인.
- **D-13 (UI 언어)**: 한국어 기본 + 영어, TOML 키-값 리소스 분리.
- **D-14 (라이선스)**: `MIT` (`LICENSE` 추가, `Cargo.toml` 기입, 제3자 고지 정리).
- **D-15 (제품/실행 파일 이름)**: 프로젝트 `MDX`, 실행 파일 `mdx` / `mdx-mcp`, `.mdx` 확장자 미연결.
- **D-16 (Markdown 범위)**: CommonMark + GFM + YAML front matter 숨김 + 제한된 안전 HTML, 원격 이미지 기본 차단.

### 작업 내용
1. `AGENTS.md` 의 추가 요구사항(git 기록 및 버전 비교, 양 끝 공백 제거, 비정상 공백 치환, 폴더 전체 검색)을 `PLAN.md` 에 반영(`1.18`, `1.19`, `8.13`, 목표 요약 13/14).
2. `PLAN.md` 의 `0.10` 완료 체크 및 각 Phase 의 `⏸` 해제.

### 변경 파일
- `AGENTS.md` (작업 단위 규칙 문구 갱신 포함)
- `PLAN.md`
- `HISTORY.md`

### 검증
- `cargo test --workspace` 기존 48개 테스트 통과 확인.

### 인수인계 사항
- 다음 작업 단위: **Phase 1.1** (`eframe` glow/wgpu 프로토타입, 한글 IME 입력 확인, 프로세스 메모리 실측).

---

## 2026-12-06 — 프로젝트 계획 수립 및 기본 구조 구축 (Phase 0)

### 작업 내용
1. **요구사항 분석 및 계획 문서**
   - `PLAN.md`: 요구사항↔단계 매핑, 아키텍처(설계 원칙·크레이트 구성·디렉터리·메모리 예산표·기술 스택),
     Phase 0~11 체크리스트, VS Code git 벤치마킹 매핑표, 위험 요소, 기본 단축키
   - `HISTORY.md`: 작성 규칙(새 내용은 항상 앞쪽), 결정 필요 사항 D-01~D-16 + 추천안
2. **Cargo 워크스페이스** (edition 2024, MSRV 1.85, resolver 3)
   - 빌드 프로필: `release`(thin LTO, strip), `dist`(fat LTO, 배포 스크립트용), 개발 빌드 시 의존성 opt-level 2
   - `.cargo/config.toml`: Windows MSVC 정적 CRT (VC++ 재배포 패키지 없이 실행)
   - GUI·렌더링 계열 의존성은 결정 전이므로 **넣지 않았다**. 외부 의존성: encoding_rs, chardetng, serde(+json), toml, thiserror, memchr
3. **크레이트 10개** (모든 상수/함수/트레이트/주요 반복문에 한국어 주석)
   - `mdx-core`
     - `encoding`: `Charset`(UTF-8/BOM, UTF-16 LE/BE ±BOM, 레거시), 탐지(BOM → BOM 없는 UTF-16 휴리스틱 → UTF-8 유효성 → chardetng, 표본 64KB),
       디코딩(BOM 제거, 오류 여부), 인코딩(표현 불가 문자 위치를 오류로 보고 / '?' 치환 버전 별도), 선택 가능 캐릭터셋 목록, 라벨 해석(cp949 등)
     - `lines`: 줄바꿈 종류 탐지, 블록 단위 스트리밍 줄 수 계산(CR/LF/CRLF, 블록 경계에 걸친 CRLF, UTF-16 홀수 바이트 경계 처리)
     - `language`: 약 50개 언어 표(VS Code 언어 ID 기준), 파일명 → 확장자 → 셔뱅 순 탐지
     - `file_info`: 상태 표시줄 정보, 고정 메모리(64KB + 1MB)로 파일 검사
     - `command`: 커맨드 레지스트리(메타데이터·JSON 인자 스키마·부작용 종류·MCP 노출 여부·기본 단축키), 내장 커맨드 ID 목록(`command::ids`)
     - `buffer`: `TextBuffer` 트레이트, `Position`/`Selection` (구현체는 Phase 1)
     - `theme`: 테마 모델(TOML), `TokenKind` 17종, 내장 light/dark 테마(`assets/themes`)
     - `memory`: 512MB 상한, 대용량 임계값 등 상수, 예산표, 스레드 안전 `BudgetTracker`
   - `mdx-syntax`: `LineHighlighter` 트레이트(줄 단위 + 상태 체크포인트 설계), `PlainHighlighter`
   - `mdx-markdown`: `ViewMode`(문서/텍스트), md 파일은 문서 모드로 시작
   - `mdx-mermaid`: `DiagramRenderer` 트레이트, 도표 종류 판별(`detect_kind`)
   - `mdx-print`: A4 `PageSetup`(pt 단위), **페이지 분할 알고리즘**(경계에 걸린 블록은 다음 페이지로 넘기고 공백 유지,
     큰 이미지 축소, 줄 경계 분할, 고아/과부 줄 방지, 제목 붙여 두기, 페이지 맨 위 간격 생략), `PrintBackend` 트레이트
   - `mdx-git`: `GitCli`(PATH 탐색, Windows 콘솔 창 숨김, `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`,
     `core.quotepath=false`), VS Code `GitStatusParser`/상태 분류 이식
   - `mdx-mcp`: 커맨드 → MCP 도구 정의(JSON, annotations 포함), 도구 이름 정규화, `mdx-mcp` 실행 파일(스텁)
   - `mdx-ext-api`: `extension.toml` 매니페스트 형식·검증(API 버전, ID 형식, 커맨드 ID 접두사 강제)
   - `mdx-ext-host`: 확장 폴더 탐색(오류 수집, ID 중복 처리)
   - `mdx-app`: 실행 파일 `mdx` — GUI 없음. 개발용 `--info <파일>`, `--git-status [폴더]`, `--version`, `--help`
4. **배포 스크립트**
   - `scripts/dist.bat [x64|arm64]`: 호스트 아키텍처 검사(x64 는 x64 PC 에서만, arm64 는 x64/ARM64 PC), rustup 타깃 설치,
     `--profile dist` 빌드, `cargo pkgid` 로 버전 추출, `dist\mdx-<버전>-windows-<arch>.zip` 생성(bsdtar, 없으면 PowerShell)
   - `scripts/dist.sh [linux-x64|windows-arm64]`: Linux x86-64 → `linux-x86_64.tar.gz`, Linux ARM64 → cargo-xwin 으로
     `windows-arm64.zip` 교차 빌드 (D-11 미결)
   - 배포판 구성: `mdx(.exe)`, `mdx-mcp(.exe)`, README.md, LICENSE(있으면), THIRD_PARTY_NOTICES.md, `extensions/`
5. 기타: `.gitignore`, `.gitattributes`(sh=LF, bat=CRLF), `README.md`, `THIRD_PARTY_NOTICES.md`(VS Code MIT 고지),
   예제 확장 `extensions/example-hello/extension.toml`

### 조사 내용 (근거)
- VS Code `extensions/git/src/` 파일 목록을 GitHub API 로 확인 → PLAN.md §4 매핑표 작성.
  `git.ts` 의 `GitStatusParser`, `repository.ts` 의 상태 분류 switch, `api/git.d.ts` 의 `Status` 를 직접 읽고 이식.
  VS Code 는 상태 조회에 `git status -z -uall`, 로그에 `-c i18n.logOutputEncoding=UTF-8` 를 사용.
- 순수 Rust Mermaid 렌더러 후보 검색: merman, mermaid-rs-renderer, ariel-rs, mmdflux, rusty-mermaid, mermaid-rs (D-03)
- encoding_rs 는 UTF-16 인코더를 제공하지 않고(출력 인코딩이 UTF-8 로 바뀜), `encode()` 는 표현 불가 문자를 `&#NNNN;` 으로
  바꾸므로 편집기에 부적합 → `encode_from_utf8_to_vec_without_replacement` 로 직접 처리.
- chardetng 1.0 API: `EncodingDetector::new(Iso2022JpDetection)`, `guess(tld, Utf8Detection)`.

### 검증
- `cargo test --workspace`: **48개 통과, 실패 0** (Windows x64, rustc 1.99.1)
- `cargo clippy --workspace --all-targets`: 경고 0 (deprecated `fetch_update` 는 MSRV 호환 CAS 루프로 교체)
- `mdx --info AGENTS.md ...` / `mdx --git-status .` 실행 확인 (한글 출력, CRLF/LF 판정, 그룹 분류 정상)
- `scripts\dist.bat` (인자 생략 → x64) 실행 → `dist\mdx-0.1.0-windows-x86_64.zip` 생성
  (mdx.exe, mdx-mcp.exe, README.md, THIRD_PARTY_NOTICES.md, extensions/), 코드 페이지 949 → 실행 후 949 로 복구 확인
- **미검증**: `scripts\dist.bat arm64`(ARM64 빌드 도구 필요), `scripts/dist.sh`(문법 검사 `bash -n` 만 통과, Linux 실기 미실행)

### 인수인계 사항
- **다음 작업 순서**: 사용자에게 🔴 결정(D-01, D-05, D-06, D-12, D-13) 확인 → Phase 1.1 GUI 프로토타입(한글 IME·메모리 실측).
- GUI 연결 시 `mdx-app` 릴리스 빌드에 `windows_subsystem = "windows"` 지정 필요.
  `--info` 같은 콘솔 출력 명령은 부모 콘솔에 붙는(AttachConsole) 방식으로 유지할 것.
- `dist.bat` 는 **CRLF + UTF-8** 이어야 한다. 1~5행(코드 페이지 변경 전)에는 ASCII 만 사용. `chcp 65001` 후 끝에서 원래 코드 페이지로 복구.
- `dist.sh` 를 커밋할 때 실행 권한 부여: `git add --chmod=+x scripts/dist.sh` (Windows 는 filemode=false)
- 내장 테마는 `include_str!("../../../assets/themes/*.toml")` 로 바이너리에 포함됨 — 경로 이동 시 함께 수정.
- 예제 확장 매니페스트는 mdx-ext-api / mdx-ext-host 테스트가 읽으므로 형식 변경 시 함께 수정.
- 언어 탐지에서 `.m` 은 Objective-C 로 처리(MATLAB 과 충돌), `.mdx` 는 연결하지 않음(D-15).
- 캐릭터셋 탐지의 `region_hint` 는 아직 CLI 에서 None — Phase 2.6 에서 OS 로캘 연동.
- `git status` 의 이름 변경 항목: `path` = 원래 경로, `rename` = 새 경로 (VS Code 와 동일한 필드 의미, `-z` 출력은 새 경로가 먼저 나옴).

---

## 2026-12-14 — 언어별 기본 프로그램 등록, Linux 파일 연결, 「기본 프로그램」 탭 (Phase 17.4~17.6)

### 작업 내용
1. **공통 규칙 (`assoc.rs`)**: 대상 언어, OS 별 제외 확장자(Windows `.bat`/`.cmd`, Linux `.sh`/`.bash`/`.zsh`/`.ksh`, `.js` 는 D-23 에 따라 허용), 정렬(Markdown 최상단), 상태 모델, 화면·커맨드 공용 진입점을 모았다. 강조 지원 판정은 `mdx_syntax::supports_highlighting` 정적 표를 쓰고, 실제 문법 조회 결과와 같은지 테스트한다.
2. **Windows (`win_assoc.rs`)**: 언어 단위 ProgId(`MDX.Markdown`, `MDX.Source.<언어>`)로 확장했다. 기존 연결(HKCR 기본값·`OpenWithProgids`·`UserChoice`)이 있으면 `.ext` 기본값을 쓰지 않고 후보로만 등록한다. 언어 해제는 해당 항목만 지우고, 남은 언어가 없을 때만 공용 키를 지운다.
3. **Linux (`linux_assoc.rs`)**: `mdx-editor.desktop`, `mimeapps.list`, 필요한 확장자만 전용 MIME 유형(`text/x-mdx-ext-<확장자>`)을 만들고, 추가한 항목을 `mdx/file-associations.json` 에 기록해 그것만 되돌린다. 영상 등 비텍스트 유형, `text/plain`, 셸 스크립트·실행 파일을 함께 묶는 유형은 사용하지 않는다.
4. **화면/커맨드**: 「기본 프로그램」 탭에 언어 목록·선택 언어·상태·등록·해제를 두었다(「Windows 기본 앱 설정 열기」는 Windows 만). `app.registerFileAssociation` / `app.unregisterFileAssociation` / `app.fileAssociationStatus` 를 추가해 MCP 로도 제공한다. 기존 `app.*MdAssociation` 은 Windows 에 유지했다.

### 기존 동작에서 바뀐 점
- **확정 안내**: `SHOpenWithDialog` 대신 `ms-settings:defaultapps?registeredAppUser=MDX` 를 연다(확장자가 여러 개라 한 화면에서 고르도록).
- **기본 앱 판정**: Windows 11 의 `UserChoiceLatest` 를 먼저 읽는다. 이 PC 는 `UserChoice` 없이 `UserChoiceLatest` 만 있어 기존 코드로는 상태를 알 수 없었다.
- **`Applications\mdx.exe` 보존**: 다른 확장자에서 사용자가 `mdx.exe` 를 직접 골라 둔 경우 마지막 언어를 해제해도 이 키를 남긴다.
- **`.md` 등록**: 시스템 연결이 이미 있으면 `.md` 도 후보로만 등록한다(이전에는 `HKCU` 만 확인).

### 변경 파일
- 신규: `crates/mdx-app/src/{assoc.rs,linux_assoc.rs}`
- 수정: `crates/mdx-app/src/{win_assoc.rs,settings_ui.rs,state.rs,lib.rs}`, `crates/mdx-core/src/command.rs`, `crates/mdx-syntax/src/lib.rs`
- `assets/i18n/{ko.toml,en.toml}`, `README.md`, `docs/{USER_GUIDE.md,MCP_SETUP.md}`, `PLAN.md`, `HISTORY.md`

### 검증
- Windows `cargo test --workspace`: 115개 통과, 실패 0. Windows 등록 테스트는 격리 레지스트리 키만 사용.
- `cargo clippy --workspace --all-targets -- -D warnings`: Windows·Linux 타깃 모두 경고 0.
- **Linux 실제 실행 (WSL1 Ubuntu 22.04)**: `cargo test -p mdx-core -p mdx-syntax -p mdx-app` 71개 통과, `mdx-launcher`/`mdx-app`/`mdx-mcp` 링크 성공.
- **Linux 끝에서 끝까지 (격리 HOME)**: MCP 로 등록 → `gio mime` 에서 등록 유형만 `mdx-editor.desktop`, `.txt`/`.sh`/영상 `.ts`/`.m2ts` 는 그대로 → `gio launch` 로 공백·`$`·한글 경로 전달 확인 → 해제 후 `mimeapps.list` 원복.
  - 이 검증에서 결함 2건을 발견해 수정: ① `globs2` 의 `cs` 패턴 사본 때문에 C 등록이 C++ 유형까지 지정, ② 실행 파일 경로에 `%` 가 있으면 GLib 이 `.desktop` 을 무시 → 등록 거부로 처리.
- **Windows 실제 레지스트리**: 읽기 전용 조회만 수행(`.md` 만 MDX 기본 앱으로 판정 = 현재 상태와 일치).
- **화면**: Windows 설정 창을 캡처해 목록·선택 표시·경고 문구 배치 확인.

### 확인하지 못한 것
- Windows 실제 등록·해제와 기본 앱 설정 페이지 열기: 이 PC 의 `.md` 가 이미 `C:\Apps\MDX\mdx.exe` 로 연결되어 있어 바꾸지 않았다. 배포판에서 수동 확인 필요.
- Linux 의 「기본 프로그램」 탭 화면, 실제 데스크톱 환경(GNOME/KDE 파일 관리자)의 더블클릭 동작. `<데스크톱>-mimeapps.list` 가 따로 있으면 그쪽이 우선하며 상태 조회는 이를 보지 않는다.
- Windows ARM64 빌드는 이번에 확인하지 않았다.

### 인수인계 사항
- Linux 해제 후에도 `update-mime-database` 가 만든 `~/.local/share/mime` 캐시 파일은 남는다(정의 내용은 비워짐).
- `.ts`, `.mts`, `.svg` 처럼 다른 용도와 겹치는 확장자는 언어 표대로 등록된다. Linux 에서 `.mts` 를 등록하면 같은 확장자의 영상 파일도 MDX 로 연결된다. `.sqlite` 는 위의 D-24 참고.
- **11.3 관련**: 이 PC 의 WSL 이 다시 실행되어 Linux 링크와 테스트가 가능했다. GUI 실행과 `dist.sh` 는 확인하지 않아 `11.3` 은 미완료로 둔다. 검증용 Rust 툴체인은 WSL `/tmp` 에 설치했다가 삭제했다.
- WSL 의 cargo 1.100.1 은 `mdx-app` 의 `mdx-mcp` 미사용 의존성 경고를 낸다(기존 `Cargo.toml`, 이번 변경 아님).

---

## 2026-12-14 — 파일 툴바 및 Material Icons 적용 (Phase 17.2)

### 작업 내용
1. 메뉴 바로 아래 전체 폭의 파일 툴바를 추가하고 「새 파일」·「저장」·「다른 이름으로 저장」·「불러오기」 순서로 버튼을 배치했다. 높이는 메뉴 줄과 동일한 본문 글꼴 높이 기준으로 계산한다.
2. 기존 `file.new` / `file.save` / `file.saveAs` / `file.open` 커맨드를 재사용하고, 각 버튼에 명령 이름과 단축키를 포함한 툴팁을 추가했다.
3. `assets/images/note_add_*.svg`, `folder_open_*.svg`, `save_*.svg`, `save_as_*.svg` 를 바이너리에 포함해 `resvg` 로 1회 래스터화한 뒤 텍스처를 캐싱했다. 아이콘 색상은 현재 테마의 글자색을 따라 밝은/어두운 테마 모두에서 식별 가능하도록 했다.
4. 아이콘 파싱 실패 시 사용자에게 오류를 알리고 기존 동작을 수행하는 문자 버튼으로 폴백하도록 했다.
5. Google Material Icons 의 Apache License 2.0 출처·사용 파일·사용 위치를 `THIRD_PARTY_NOTICES.md` 에 추가하고 `scripts/gen_notices.ps1` 에도 반영해 고지가 자동 생성 때 유지되도록 했다.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `crates/mdx-app/Cargo.toml`, `Cargo.lock`
- `THIRD_PARTY_NOTICES.md`, `scripts/gen_notices.ps1`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 17개 통과, 실패 0 (`renders_all_toolbar_svg_assets` 포함).
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo clippy -p mdx-app --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `cargo run -p mdx-launcher -- --measure-mem 0.75`: GUI 정상 기동·종료, `renderer=glow`, `private_mb=61.69`, `working_set_mb=116.36`.
- `scripts/gen_notices.ps1`: 520개 크레이트와 Material Icons 고지를 포함해 문서 재생성 성공.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 툴바 아이콘은 외부 배포 파일 경로를 읽지 않고 빌드 결과에 포함되므로, 배포 스크립트에 `assets/images` 폴더를 별도로 복사할 필요는 없다.
- SVG는 원본 색상 `#e3e3e3` 으로 래스터화하되 egui 버튼의 텍스트 색상 틴트를 적용하므로 테마 전환에 따라 재래스터화하지 않는다.
- 다음 미완료 Phase 17 작업은 `17.4`(공통/Windows 기본 프로그램 등록 규칙)부터다.

---

## 2026-12-14 — 설정 창 5개 탭 분리 (Phase 17.3)

### 작업 내용
1. 설정 창 상태에 현재 선택 탭(`SettingsTab`)을 추가하고 「일반」·「글꼴」·「편집기」·「Git·MCP」·「기본 프로그램」 5개 탭 UI를 구성했다.
2. 기존 설정 항목의 동작과 즉시 TOML 저장 방식을 유지하면서, 선택한 탭의 영역만 렌더링하도록 설정 본문을 분리했다.
3. Windows 의 기존 `.md` 파일 연결 등록 영역을 「기본 프로그램」 탭으로 이동했다. 같은 탭은 Linux 빌드에서도 표시하며, Linux 파일 연결 구현은 `17.5`에서 연결하도록 공용 진입점을 남겼다.
4. 새 기본 프로그램 탭 라벨과 Linux 안내 문구의 한국어/영어 리소스를 추가하고, 5개 탭을 순서대로 렌더링하는 단위 테스트를 추가했다.

### 변경 파일
- `crates/mdx-app/src/{state.rs,settings_ui.rs}`
- `assets/i18n/{ko.toml,en.toml}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 16개 통과, 실패 0 (`renders_every_settings_tab` 포함).
- `cargo test -p mdx-core i18n`: 2개 통과, 실패 0.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo clippy -p mdx-app --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- `17.2` 는 이미지 생성이 필요한 사용자의 요청에 따라 건너뛰었으며 `PLAN.md` 에서 미완료로 유지했다.
- 다음 연결 작업은 `17.4`/`17.5` 의 OS 별 등록 기능과 `17.6` 의 언어별 기본 프로그램 UI다.
- Linux 타깃 검증을 위해 이 PC 의 `rustup` 에 `x86_64-unknown-linux-gnu` 표준 라이브러리를 설치했다.

---

## 2026-12-14 — 열린 파일 탭 줄 전체 폭 확장 (Phase 17.1)

### 작업 내용
1. 열린 파일 탭 줄을 `CentralPanel` 안에서 메뉴 바로 다음의 독립 `Panel::top` 으로 이동했다.
2. 탭 패널을 좌측 사이드바보다 먼저 배치해 사이드바가 열려 있어도 메뉴·상태 표시줄처럼 창 전체 폭(사이드바 위 포함)을 차지하도록 했다.
3. 탭 내용이 짧은 경우에도 배경과 테두리가 가용 폭 전체를 유지하도록 탭 프레임의 최소 폭을 적용했다.
4. 개별 탭의 좌측 정렬·크기, 새 파일·닫기·탭 전환, Markdown 「문서 / 텍스트」 전환 버튼의 우측 배치는 유지했다.

### 변경 파일
- `crates/mdx-app/src/app.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-app`: 15개 통과, 실패 0.
- `cargo clippy -p mdx-app --all-targets -- -D warnings`: 경고 0.
- `cargo run -p mdx-launcher -- --measure-mem 0.75`: GUI 정상 기동·종료, `renderer=glow`, `private_mb=59.26`, `working_set_mb=117.80`.
- `git diff --check`: 오류 없음.

### 인수인계 사항
- 다음 작업 단위는 `17.2`(메뉴 바로 아래 새 파일/저장/다른 이름으로 저장/불러오기 툴바 추가)이다.
- 탭 줄 폭 초과 시 스크롤 처리는 기존과 같이 Phase 17 범위에 포함하지 않았다.

---

## 2026-12-14 — `.js` 기본 프로그램 등록 허용 확정 (D-23)

### 확정된 결정
- **D-23 (B안)**: `.js` 는 제외하지 않고 모든 OS 에서 등록을 허용한다. Windows 에서 직접 실행이 가능하지만 개발자가 자주 쓰는 확장자이기 때문에 예외로 둔다.

### 작업 내용
1. `PLAN.md` 의 `17.4` 에 결정을 반영. 소스 코드는 변경하지 않음.
2. Windows 의 `.js` 는 시스템에 실행 연결이 있어 `17.4` 의 「기존 연결 보호」에 따라 후보로만 등록되므로, 「등록 완료」가 아니라 Windows 에서 확정하라는 안내를 내도록 `17.4` 에 명시.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- 미결 결정 사항이 남아 있지 않음을 확인.

### 인수인계 사항
- 아래 계획 등록 기록의 「구현 전에 D-23 확인」은 해소되었다.
- 현재 `win_assoc.rs` 의 안내 분기는 `UserChoice` 가 다른 앱일 때만 선택 창을 띄운다. `UserChoice` 없이 시스템(HKLM) 연결만 있는 `.js` 같은 경우도 확정 안내가 나가도록 `17.4` 에서 판정을 넓혀야 한다.

---

## 2026-12-14 — 기본 프로그램 등록 확장 작업 계획 추가 (Phase 17.4~17.6)

### 작업 내용
1. 사용자 요청을 `PLAN.md` 에 반영. 소스 코드는 변경하지 않음.
   - 기본 프로그램 등록 대상을 `.md` 에서 문법 강조를 지원하는 언어의 소스 파일 확장자로 확장 (`17.4`).
   - 설정 창에 「기본 프로그램」 탭을 따로 두고, 언어 선택 후 「기본 프로그램 등록」 버튼으로 등록. 목록 최상단은 Markdown (`17.6`).
   - `.bat`, `.cmd` 처럼 OS 가 직접 실행하는 확장자는 목록과 등록에서 제외. 단 Windows 에서는 `.sh`, Linux 에서는 `.bat`·`.cmd` 를 등록할 수 있어야 한다.
   - 이에 따라 지금 Windows 전용인 등록 기능을 Linux 에도 추가 (`17.5`).
2. `PLAN.md` 목표 요약(추가 7)과 「위험 요소와 대응」에 항목 추가.
3. **정정**: 아래 D-22 확정 기록의 「설정 창 탭 4개, `.md` 등록 영역은 「일반」 탭」은 「5개 탭, 등록 영역은 「기본 프로그램」 탭」으로 바뀐다. D-19(Windows 전용 `.md` 등록)의 범위는 Linux 까지 넓어진다.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- 강조 지원 언어는 임시 테스트로 `SyntaxEngine::get_syntax` 결과를 확인한 뒤 테스트 파일을 삭제했다.
  - 지원 36개: Markdown, Rust, C, C++, C#, Java, Kotlin, Go, Python, JavaScript, TypeScript, JSON, YAML, TOML, XML, HTML, CSS, SQL, Shell Script, PowerShell, Batch, Lua, Ruby, PHP, Perl, R, Scala, Haskell, Objective-C, Objective-C++, LaTeX, Makefile, Dockerfile, INI, Properties, Diff.
  - 미지원 13개(등록 대상 아님): Plain Text(`.txt`, `.log`), SCSS, Less, Swift, Dart, F#, Visual Basic, Zig, Assembly, Protocol Buffers, CMake, Ignore, CSV.

### 인수인계 사항
- 현재 `win_assoc.rs` 는 `HKCU` 의 `.md` 기본값이 비어 있으면 MDX ProgId 를 써 넣는다. 이 방식을 다른 확장자에 그대로 확장하면 시스템의 기존 연결(예: Python 설치 시의 `.py` 실행)을 가리므로 `17.4` 에서 바꾼다.
- 작업자 해석: `.ps1`(Windows 기본 동작은 편집기로 열기), `.py`·`.rb`·`.pl` 등(별도 인터프리터 설치 필요)은 「OS 가 직접 실행」에 넣지 않고 등록 가능으로 두었다. `.vbs` 는 Visual Basic 이 강조 미지원이라 목록에 없다.
- Linux 는 이 PC 에서 실기 확인을 할 수 없다 (`11.3` 과 같은 제약).
- `Makefile`, `Dockerfile`, `CMakeLists.txt` 처럼 확장자 없는 파일 이름은 확장자 연결로 등록할 수 없다.
- 확장 기능이 추가한 언어는 계획 범위에 넣지 않았다 (내장 언어 표 기준).
- 구현 전에 위의 `D-23` 을 확인한다. 구현 순서: `17.1` → `17.2` → `17.3` → `17.4` → `17.5` → `17.6`.

---

## 2026-12-14 — Phase 17 결정 사항 확정 (D-21, D-22)

### 확정된 결정
- **D-21 (A안)**: 탭 줄은 사이드바가 열려 있어도 창 전체 폭(사이드바 위까지)을 차지한다.
- **D-22 (B안)**: 「Git·MCP」를 별도 탭으로 분리한다. 설정 창 탭은 「일반」·「글꼴」·「편집기」·「Git·MCP」 4개다.

### 작업 내용
1. `PLAN.md` 의 `17.1`, `17.3` 에 결정 내용을 반영. 소스 코드는 변경하지 않음.
2. Windows 전용 `.md` 기본 프로그램 등록 영역은 Git·MCP 와 관련이 없어 「일반」 탭에 두는 것으로 정리했다 (작업자 판단).

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `17.1` ~ `17.3` 은 `[ ]` 상태이며 미결 결정 사항은 남아 있지 않다.

### 인수인계 사항
- 아래 Phase 17 계획 등록 기록의 「D-21, D-22 확인」 항목은 해소되었고, `17.3` 의 탭 구성은 3개가 아니라 4개다.
- 다음 작업 단위는 `17.1` → `17.2` → `17.3` 구현이다.

---

## 2026-12-14 — 탭 줄·툴바·설정 탭 작업 3건 계획 등록 (Phase 17)

### 작업 내용
1. `PLAN.md` 목표 요약에 「추가 6」을 `Phase 17` 로 연결.
2. 다음 3건을 미완료 항목으로 등록.
   - `17.1` 탭 목록 영역을 가로 전체로 확장 (탭 크기·좌측 정렬 유지).
   - `17.2` 메뉴 아래 가로 전체 툴바 (새 파일, 저장, 다른 이름으로 저장, 불러오기 아이콘, 높이는 메뉴 줄과 동일).
   - `17.3` 설정 창을 「일반」·「글꼴」·「편집기」 탭으로 분리.
3. 소스 코드는 변경하지 않음.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `17.1` ~ `17.3` 이 `[ ]` 상태로 등록되었고 기존 항목의 체크 상태는 바꾸지 않았다.

### 인수인계 사항
- 구현 전에 위의 `D-21`, `D-22` 를 확인한다.
- `17.1`: 코드상 `app.rs` 의 `draw_tab_bar` 는 `egui::Frame` 이 내용 폭에 맞춰져, Markdown 파일(우측 모드 버튼이 폭을 채움)이 아니면 배경이 탭 폭까지만 그려진다. 탭 줄이 `CentralPanel` 안에 있으므로 D-21 A안은 사이드바보다 먼저 `Panel::top` 으로 옮겨야 한다.
- `17.2`: `mdx_menubar` 패널 바로 다음에 `Panel::top` 을 추가한다. 「다른 이름으로 저장」에 맞는 글꼴 기호가 없을 수 있어 아이콘은 `Painter` 로 직접 그리는 방식을 권장한다.
- 탭이 창 폭을 넘을 때의 처리(스크롤 등)는 이번 범위에 포함하지 않았다.

---

## 2026-12-14 — 한글 입력 수동 확인 (Phase 16.3 후속)

### 작업 내용
- 사용자가 실제 창(Windows x64)에서 한글 입력이 정상 동작함을 확인. 아래 16.3 기록의 「한글 IME 조합 입력 수동 확인 필요」 항목은 Windows x64 에 대해 해소됨.

### 변경 파일
- `HISTORY.md`

### 검증
- 사용자 수동 확인 (Windows x64).

### 인수인계 사항
- Windows ARM64 와 Linux(x86-64) 의 한글 입력은 확인되지 않았다.

---

## 2026-12-14 — Markdown 이외 파일은 열자마자 바로 편집 (Phase 16.3)

### 작업 내용
1. **원인**: 편집 영역의 egui Id(`editor_id`)가 실제 위젯에 연결되어 있지 않아, 클릭으로 준 포커스를 egui 가 다음 프레임에 회수했다. 헤드리스 재현에서 클릭 후 한 글자만 입력되고 포커스가 사라지는 것을 확인. `ui.interact(rect, editor_id, ..)` 로 연결해 해결.
2. **자동 포커스**: Markdown 이 아닌 파일과 새 파일은 열거나 탭을 전환하면 클릭 없이 입력할 수 있다 (`AppState::claim_editor_autofocus`). 확인 모달이 떠 있으면 포커스를 가져오지 않는다.
3. **포커스가 유지되면서 드러난 문제 수정**
   - 방향키·Tab·Esc 가 포커스를 다른 위젯으로 옮기지 않도록 잠금 (`EDITOR_KEY_FILTER`).
   - Ctrl+Tab 이 들여쓰기를 넣지 않도록 제외.
   - Space/Enter 의 egui 가짜 클릭으로 커서가 마우스 위치로 튀지 않도록 `clicked_by(Primary)` 사용.
   - 확인 모달 뒤의 문서에 입력되지 않도록 `accept_input` 옵션 추가.
4. **비 Markdown 파일이 읽기 전용에 갇히는 경로 차단** (`DocumentTab::normalize_view_mode`)
   - 문서 모드의 `.md` 를 `.txt` 등으로 「다른 이름으로 저장」, 또는 언어를 수동 변경한 경우 텍스트 모드로 전환.
   - `markdown.setMode` 명령/MCP 는 비 Markdown 파일의 문서 모드 요청을 거부.
5. Markdown 파일의 「문서 / 텍스트」 동작은 그대로다 (열면 문서 모드, 텍스트 모드 전환 후에는 클릭하여 입력).
6. `docs/USER_GUIDE.md` 에 「바로 입력」 안내 추가.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `document.rs`, `editor_widget.rs`, `state.rs`
- `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: 98개 통과, 실패 0. 신규 테스트는 `editor_widget` 5개, `state` 1개.
- 수정 일부(위젯 Id 연결, `clicked_by`, Ctrl+Tab 제외)를 임시로 되돌리면 `editor_widget` 신규 테스트 5개가 모두 실패함을 확인한 뒤 원복.
- `cargo clippy --workspace --all-targets -- -D warnings` (Windows): 경고 0.
- **Linux 타깃 `clippy` 는 실행하지 못함**: 이 PC 툴체인에 `x86_64-unknown-linux-gnu` 표준 라이브러리가 설치되어 있지 않음 (설치 목록은 `x86_64-pc-windows-msvc` 뿐). 이번 diff 에는 OS 별 조건부 컴파일 코드가 없음.
- 실행 확인: `mdx.exe --measure-mem 1.5` — `AGENTS.md` private 60.74MB, `Cargo.toml` private 56.73MB (renderer=glow), 정상 종료.
- 참고: 첫 `cargo test --workspace` 는 `mdx_core` 테스트 실행 파일이 로딩 단계(시스템 DLL 만 로드, CPU 0초)에서 1시간 40분간 멈춰 중지했다. 재실행은 12초 만에 통과했으며, 멈춘 원인은 확인하지 못함.

### 인수인계 사항
- 실제 창에서의 **한글 IME 조합 입력**은 헤드리스로 확인할 수 없어 수동 확인이 필요하다.
- 자동 포커스는 파일 열기·탭 전환 때만 동작한다. 줄 이동, 메뉴, 스크롤바 등을 누른 뒤에는 편집 영역을 다시 클릭해야 한다.
- 기존 특이 동작(미수정): Ctrl+K 조합은 O/Esc 를 누를 때까지 대기 상태로 남는다. O 보다 Ctrl 을 먼저 떼면 폴더 열기 창이 뜨면서 편집기에 "o" 도 입력되고, 실수로 Ctrl+K 를 누른 뒤 처음 친 "o" 는 폴더 열기 창을 띄운다. 포커스가 유지되게 되어 전보다 눈에 띌 수 있다.
- Linux 타깃 검사를 다시 하려면 `rustup target add x86_64-unknown-linux-gnu` 가 필요하다.
- 남은 미완료 항목은 `11.3`, `11.4` (Linux 호스트 필요) 뿐이다.

---

## 2026-12-14 — Tab 입력 시 대체 공백 개수 설정 지원 (Phase 16.2)

### 작업 내용
1. `AppConfig::tab_size` 의 허용 범위를 1~16으로 정의하고, 구버전·외부 TOML 및 저장 시 적용되는 보정 기능을 추가.
2. 설정 화면의 「Tab 입력 시 공백 삽입」 아래에 공백 개수를 직접 입력하는 `DragValue` 컨트롤을 추가하고, 공백 삽입이 꺼져 있을 때는 비활성화.
3. 실제 Tab 입력과 선택 줄 들여쓰기, Shift+Tab 내어쓰기가 동일한 보정된 공백 개수를 사용하도록 연결.
4. 구버전 설정 기본값 4, 사용자 지정 공백 개수의 저장·복원, 범위 밖 값 보정 단위 테스트를 보강하고 `PLAN.md` 의 `16.2`를 완료 처리.

### 변경 파일
- `crates/mdx-core/src/config.rs`, `crates/mdx-app/src/settings_ui.rs`, `crates/mdx-app/src/editor_widget.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-core -p mdx-app` 통과.
- `cargo clippy -p mdx-app -p mdx-core --all-targets -- -D warnings` 통과.

### 인수인계 사항
- 다음 작업 단위는 `16.3` (Markdown 이외 파일을 연 즉시 편집 가능하도록 모드 처리 개선)이다.
- Tab 공백 개수 기본값은 기존 값인 4이며, 외부 설정값은 실제 사용 전에 1~16 범위로 보정된다.

---

## 2026-12-14 — 언어·글꼴 목록 선택 항목 텍스트 좌측 정렬 (Phase 16.1)

### 작업 내용
1. 프로그래밍 언어 선택 창의 각 선택 버튼을 `Button::left_text` 기반으로 렌더링해, 전체 폭 행과 선택 상태는 유지하면서 항목 텍스트를 좌측 정렬.
2. 설정 화면 글꼴 목록의 「시스템 기본값」 및 글꼴 후보 행에도 동일한 좌측 정렬 방식을 적용.
3. `PLAN.md` 의 `16.1` 을 완료 처리.

### 변경 파일
- `crates/mdx-app/src/app.rs`, `crates/mdx-app/src/settings_ui.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo check -p mdx-app` 통과.
- `cargo test -p mdx-app` 통과.

### 인수인계 사항
- 다음 작업 단위는 `16.2` (「Tab 입력 시 공백 삽입」 기능의 대체 공백 개수 설정 입력 및 실제 입력 동작 연동)이다.
- 좌측 정렬은 기존 전체 폭 `selectable` 버튼의 선택·클릭·스크롤 동작을 그대로 유지한 상태로 라벨 배치에만 적용했다.

---

## 2026-12-14 — 후속 UI·편집 설정 작업 3건 계획 등록 (Phase 16)

### 작업 내용
1. `PLAN.md` 목표 요약에 UI 목록 정렬, Tab 공백 개수 설정, 비-Markdown 파일 즉시 편집 요구사항을 `Phase 16`으로 연결.
2. 다음 3건을 각각 미완료 체크 항목으로 등록.
   - 프로그래밍 언어 선택 창 및 설정 화면 글꼴 목록의 선택 항목 텍스트 좌측 정렬.
   - 설정 화면의 「Tab 입력 시 공백 삽입」에서 대체할 공백 개수 입력 지원.
   - Markdown 이외 파일을 연 즉시 편집 가능하도록 개선.
3. 실제 소스 코드와 사용자 동작은 변경하지 않고 문서에 작업 사항만 등록.

### 변경 파일
- `PLAN.md`, `HISTORY.md`

### 검증
- `PLAN.md` 에 `16.1` ~ `16.3` 이 `[ ]` 상태로 등록되었고, 기존 완료 항목은 변경되지 않았음을 확인.
- 소스 코드 파일은 변경하지 않음.

### 인수인계 사항
- 다음 작업 단위는 `Phase 16` 구현이며, `16.1` → `16.2` → `16.3` 순서로 진행할 수 있다.
- `16.3` 구현 시 Markdown 파일의 기존 초기 문서 모드 및 「문서 / 텍스트」 전환 동작을 유지해야 한다.

---

## 2026-12-06 — 프로젝트 라이선스를 Apache License 2.0 으로 변경 (D-14 정정)

### 정정 내용 (D-14)
- 기존 `D-14` 에서 확정했던 프로젝트 라이선스 `MIT` 를 사용자 요청에 따라 **`Apache-2.0` (Apache License, Version 2.0)** 으로 변경했다.
- 제3자 구성 요소(Visual Studio Code MIT 이식 코드 및 의존 크레이트)의 원본 라이선스 고지(`THIRD_PARTY_NOTICES.md`, `mdx-git` 출처 주석 등)는 그대로 유지했다.

### 작업 내용
1. `LICENSE` 파일을 Apache License, Version 2.0 (January 2004) 전문 및 저작권 고지(`Copyright 2026 MDX Contributors (HJOW)`)로 교체.
2. 루트 `Cargo.toml` 의 `[workspace.package].license` 를 `"Apache-2.0"` 으로 변경하고, 워크스페이스 하위 11개 크레이트(`crates/*/Cargo.toml`) 모두에 `license.workspace = true` 를 명시해 `cargo metadata` 기준 전 크레이트가 `Apache-2.0` 을 상속하도록 통일.
3. Windows 실행 파일 리소스(`crates/mdx-launcher/build.rs` 의 `LegalCopyright`), `README.md`, 자체 작성 문법 정의 7종(`assets/syntaxes/*.sublime-syntax`) 및 `crates/mdx-syntax/src/lib.rs`, `PLAN.md` 의 MDX 자체 라이선스 표기를 `Apache License 2.0` 으로 갱신.

### 변경 파일
- `LICENSE`, `Cargo.toml`, `README.md`, `PLAN.md`, `HISTORY.md`
- `crates/*/Cargo.toml` (11개 전체)
- `crates/mdx-launcher/build.rs`, `crates/mdx-syntax/src/lib.rs`
- `assets/syntaxes/{dockerfile,ini,kotlin,powershell,sql,toml,typescript}.sublime-syntax`

### 검증
- `cargo metadata --no-deps --format-version 1`: 워크스페이스 11개 크레이트 모두 `license = "Apache-2.0"` 확인.
- `cargo check --workspace` 통과 및 `THIRD_PARTY_NOTICES.md` 제3자 MIT 고지 보존 확인.

### 인수인계 사항
- 새로 배포판을 패키징(`scripts\dist.bat` / `scripts/dist.sh`)하면 변경된 Apache-2.0 `LICENSE` 와 `mdx.exe` 의 `LegalCopyright` 버전 정보가 자동 반영된다.

---

## 2026-12-06 — SQL 문법 강조, 프로그래밍 언어 선택 창 UI 개선 및 배포판 최종 검증 (Phase 15 & Phase 12.5)

### 작업 내용
1. **SQL 문법 강조 지원 (`15.1`, `15.2`, `15.3`)**:
   - `assets/syntaxes/sql.sublime-syntax`: MIT 라이선스 자체 작성 SQL 문법 정의 추가(표준 ANSI SQL CTE·윈도우 함수·DDL/DML/TCL 및 PostgreSQL `$$...$$`·`::`, MySQL `#` 주석·백틱, T-SQL `[...]`·`@var`, PL/SQL `:bind`, `$1` 파라미터, 다중 줄 주석/문자열).
   - `crates/mdx-syntax/src/lib.rs`: `EXTRA_SYNTAXES` 에 `sql` 및 방언 별칭(`postgres`, `postgresql`, `mysql`, `mariadb`, `sqlite`, `tsql`, `plsql`) 등록 및 `get_syntax` 대소문자 정규화(거대 기본 문법 세트 초기화 없이 경량 지연 컴파일).
   - `crates/mdx-core/src/language.rs`: `sql` 확장자를 `["sql", "ddl", "dml", "psql", "pgsql", "mysql", "sqlite"]` 로 보강.
   - `crates/mdx-markdown/src/layout.rs`: Markdown 문서 모드 ```` ```sql ```` 코드 블록 강조 단위 테스트 추가.
2. **프로그래밍 언어 선택 창 UI 점검 및 개선 (`crates/mdx-app/src/app.rs`, `state.rs`)**:
   - 기존 점검에서 발견한 결함(검색창 없음, 현재 선택 언어 미표시, 불균일한 버튼 폭, 정렬 부재, 확장자 힌트 없음, `Enter` 선택 불가, 메뉴/상태표시줄 호출 경로 불일치, 비-Markdown 언어 전환 시 `view_mode` 미보정, 커스텀 확장 언어 이름 조회 누락, `lang_picker_*` i18n 하드코딩)을 모두 개선.
   - `draw_language_picker`, `filter_and_sort_languages`, `format_language_picker_row` 구현: `Plain Text` 최상단 고정 + 이름순 정렬, 이름/ID/확장자(`.ddl` 등) 실시간 검색 + 열림 시 자동 포커스 + `Enter` 첫 항목 즉시 선택 + `Esc` 닫기, 현재 언어 배지 및 `✓` 선택 강조, 균일한 전체 폭 행(`420pt` 기본 폭), 일치 개수 표시.
   - 메뉴 바(`보기 → 언어 지정…`, `보기 → 설정`) 및 상태 표시줄 클릭이 모두 커맨드 레지스트리(`VIEW_SET_LANGUAGE`, `VIEW_SETTINGS`)를 경유해 검색 초기화/포커스 동작이 일관되도록 정리.
3. **사용자 문서 갱신 및 최종 배포판·용량·메모리·MCP 검증 (`12.5`, `15.3`)**:
   - `README.md`, `docs/USER_GUIDE.md` 를 경량 런처+동적 라이브러리 구조, 별도 설정 창/기본 글꼴, Windows `.md` 기본 프로그램 등록, SQL 문법 강조, 개선된 언어 선택 창에 맞게 최신화.

### 변경 파일
- `assets/syntaxes/sql.sublime-syntax`
- `crates/mdx-core/src/language.rs`
- `crates/mdx-syntax/src/lib.rs`
- `crates/mdx-markdown/src/layout.rs`
- `crates/mdx-app/src/{app.rs,state.rs}`
- `README.md`, `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **91개 통과, 실패 0** (SQL 다중 줄 주석/방언 테스트, Markdown SQL 코드 블록 테스트, 언어 선택 창 정렬/검색 테스트, Windows `.md` 격리 레지스트리 테스트, 폰트 메타데이터 스캔 테스트, 런처 경로 해석 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- `scripts\dist.bat x64` (`dist\mdx-0.1.0-windows-x86_64.zip`, `12,719,378` B):
  - **`mdx.exe`: `306,688` B (약 299.5 KB — 기존 단일 실행 파일 대비 ~99% 감소)**
  - `mdx_app.dll`: `30,169,600` B (동일 폴더 배치)
  - `mdx-mcp.exe`: `830,464` B
- `scripts\dist.bat arm64` (`dist\mdx-0.1.0-windows-arm64.zip`, `11,623,600` B):
  - **`mdx.exe`: `300,544` B (약 293.5 KB)**
  - `mdx_app.dll`: `24,689,664` B (동일 폴더 배치)
  - `mdx-mcp.exe`: `719,872` B
- 배포판(`dist\mdx-0.1.0-windows-x86_64\`) 실행 실측:
  - `mdx.exe --measure-mem 1.5`: `renderer=glow private_mb=105.03 working_set_mb=97.92` (512MB 이내).
  - `mdx.exe --bench-large 1024` (1GB, 13,421,774줄): `elapsed_s=5.84 peak_private_mb=35.68 peak_working_set_mb=42.06` (512MB 이내).
  - `mdx-mcp.exe --headless`: `initialize` + `tools/list` 정상 응답 및 `app_registerMdAssociation` 노출 확인.

### 인수인계 사항
- 로컬 Windows 환경에서 수행 가능한 모든 단계(Phase 0~10, Phase 11 중 `11.1`/`11.2`/`11.5`~`11.8`, Phase 12~15 전체 + 언어 선택 창 UI 개선)를 완료했다.
- 남은 미실행 항목은 Linux 호스트 전용 검증 2건(`11.3` Linux x86-64 실기 배포/실행, `11.4` Linux ARM64 → Windows ARM64 교차 빌드)뿐이며, `.github/workflows/ci.yml` 및 `scripts/dist.sh`(`libmdx_app.so`/`mdx_app.dll` 포함)에 자동화 구성이 완료되어 있다.

---

## 2026-12-06 — Windows 전용 `.md` 파일 기본 프로그램 등록 기능 구현 (Phase 14)

### 작업 내용
1. **Windows 전용 파일 연결 모듈 (`crates/mdx-app/src/win_assoc.rs`, `14.1`, `14.2`, `14.4`)**:
   - 관리자 권한 없이 동작하는 현재 사용자 레지스트리(`HKCU\Software\Classes\MDX.Markdown`, `Applications\mdx.exe`, `.md\OpenWithProgids`, `MDX\Capabilities\FileAssociations`, `RegisteredApplications`) 등록/해제 및 실행 파일 경로 일치 여부 조회(`MdAssocStatus`) 구현.
   - 변경 직후 `SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ...)` 로 탐색기 연결 캐시를 즉시 갱신하고, 이미 다른 프로그램이 Windows `UserChoice` 에 고정되어 있는 경우 OS 보안 정책을 우회하지 않고 공식 `SHOpenWithDialog` 또는 `ms-settings:defaultapps` 로 사용자가 확정할 수 있도록 안내.
   - 실제 사용자 연결을 건드리지 않도록 `HKCU\Software\MDX_AssocTest_<pid>` 임시 하위 키로 격리한 등록/경로 불일치 감지/재등록/해제 단위 테스트 추가.
2. **커맨드 및 별도 설정 창 UI (`14.3`)**:
   - `mdx_core::command::ids`: `APP_REGISTER_MD_ASSOCIATION` / `APP_UNREGISTER_MD_ASSOCIATION` 추가 및 Windows 빌드(`#[cfg(windows)]`)에서만 레지스트리 등록.
   - `settings_ui.rs`: Windows 전용 「Windows 파일 연결 (.md)」 섹션 추가(상태 표시, 등록/해제 버튼, Windows 기본 앱 설정 열기 버튼; Linux 빌드에서는 완전 제외).

### 변경 파일
- `crates/mdx-core/src/command.rs`
- `crates/mdx-app/src/{lib.rs,win_assoc.rs,state.rs,settings_ui.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **88개 통과, 실패 0** (`win_assoc::tests::registers_detects_path_change_and_unregisters_in_isolated_registry_root` 통과).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0 (Linux 조건부 컴파일 경로 검증).

### 인수인계 사항
- 다음 작업 단위: **Phase 15 (SQL 문법 강조 지원)** 및 **프로그래밍 언어 선택 창 UI 점검·개선**.

---

## 2026-12-06 — 별도 OS 설정 창 분리 및 기본 글꼴 설정 기능 구현 (Phase 13)

### 작업 내용
1. **별도 OS 설정 창 (`13.1`)**:
   - `crates/mdx-app/src/settings_ui.rs` 신설: `egui::Context::show_viewport_immediate` 를 사용해 설정 창을 메인 창과 분리된 독립 OS 창으로 표시(다중 뷰포트 미지원 환경은 `ViewportClass::EmbeddedWindow` 폴백).
   - 창 닫기(`close_requested`)·`Esc` 닫기 및 이미 열려 있을 때 재호출 시 `ViewportCommand::Focus` 전송 연동.
2. **기본 글꼴 설정 코어·경량 스캔·즉시 반영 (`13.2`, `13.3`, `13.4`)**:
   - `mdx_core::config::AppConfig` 에 `font_family: Option<String>` 추가 및 구버전 TOML 하위 호환 테스트 보강.
   - `crates/mdx-app/src/fonts.rs`: Windows 레지스트리(`HKLM`/`HKCU` Fonts) 및 Linux `fc-list`/표준 폰트 폴더에서 파일 바이트를 읽지 않고 패밀리명·파일 경로·TTC 인덱스 메타데이터만 경량 수집(`discover_available_fonts`)하여 512MB 메모리 상한을 보호하고, 사용자가 선택한 글꼴 파일 1종만 온디맨드 로드(`ctx.set_fonts`)하여 재시작 없이 즉시 반영.
   - 설정 창 내 기본 글꼴 검색/목록 선택, 「시스템 기본값」 복원, 실시간 한글·영문·코드 미리보기 UI 및 `assets/i18n/{ko,en}.toml` 문자열 리소스 추가.

### 변경 파일
- `crates/mdx-core/src/config.rs`
- `crates/mdx-app/src/{lib.rs,fonts.rs,settings_ui.rs,state.rs,app.rs}`
- `assets/i18n/{ko.toml,en.toml}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **87개 통과, 실패 0** (`fonts` 레지스트리 정규화·시스템 글꼴 스캔 테스트, `config` `font_family` 하위 호환 테스트, `i18n` 키 일치 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 14 (Windows 전용 `.md` 기본 프로그램 등록 — `HKCU\Software\Classes` 등록/해제, `SHChangeNotify`, 공식 기본 앱 선택 안내, 별도 설정 창 Windows 전용 섹션 및 격리 단위 테스트)**.

---

## 2026-12-06 — D-17~D-20 확정 및 주 구현 동적 라이브러리 분리·경량 런처·스플래시 구현 (Phase 12)

### 확정된 결정 (D-17 ~ D-20)
- **D-17**: (A) 초경량 런처(`mdx-launcher` → `mdx`) + 본체 `cdylib`(`mdx-app` → `mdx_app.dll` / `libmdx_app.so`) 명시적 동적 로딩(`LoadLibraryExW` / `dlopen`) + OS 네이티브 경량 스플래시.
- **D-18**: (A) 별도 OS 뷰포트 창(`show_viewport_immediate`) + 단일 「기본 글꼴(`font_family`)」 설정(시스템 폰트 메타데이터 경량 스캔 + 선택 파일 1종 온디맨드 로드).
- **D-19**: (A) 현재 사용자 레지스트리(`HKCU\Software\Classes`) 기반 `.md` 연결 등록 + 공식 Windows 기본 앱 선택 안내 연동(관리자 권한 불필요).
- **D-20**: (A) 자체 작성 MIT `assets/syntaxes/sql.sublime-syntax` 내장 + 표준 SQL·주요 방언 및 Markdown 코드 블록 별칭 지원.

### 작업 내용
1. **`mdx-app` 동적 라이브러리 전환 (`12.1`)**:
   - `crates/mdx-app/Cargo.toml`: `crate-type = ["cdylib", "rlib"]` 설정(Windows `mdx_app.dll`, Linux `libmdx_app.so`, 단위/통합 테스트용 `rlib`).
   - `crates/mdx-app/src/lib.rs`: 기존 `main.rs` 이관 + `#[unsafe(no_mangle)] pub extern "C" fn mdx_entry(on_gui_ready: Option<SplashCloseCallback>) -> i32` C ABI 진입점(`catch_unwind` 보호) 및 본체 창 준비 완료 시 스플래시 종료 콜백 1회 호출(`OnceSplashCloser`) 연결.
2. **초경량 런처 `mdx-launcher` 및 네이티브 스플래시 (`12.2`, `12.3`, `12.4`)**:
   - `crates/mdx-launcher`: 외부 의존성 0개(`std` + OS FFI만 사용), Windows 아이콘/버전 리소스 `build.rs` 이관.
   - `loader.rs`: 실행 파일 동일 경로(`current_exe().parent()`) 기준 `LoadLibraryExW` / `dlopen` 명시적 로드 및 `mdx_entry` 심볼 조회, 누락/오류 시 콘솔 및 Windows GUI 오류 메시지 상자 안내.
   - `splash.rs`: GUI 모드에서 라이브러리 로딩 시작 전에 즉시 띄우는 보더리스 스플래시 창(Windows Win32 GDI 카드+로고, Linux `libX11.so.6` 런타임 `dlopen` 폴백), CLI/헤드리스 인자 실행 시 생략.
3. **배포 스크립트 갱신 (`12.5` 선행)**:
   - `scripts/dist.bat`, `scripts/dist.sh`: `-p mdx-launcher -p mdx-app -p mdx-mcp` 빌드 후 실행 파일과 동일 폴더에 `mdx_app.dll` / `libmdx_app.so` 함께 패키징하도록 수정.

### 변경 파일
- `Cargo.toml`
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/lib.rs` (기존 `src/main.rs`, `build.rs` 제거)
- `crates/mdx-launcher/{Cargo.toml,build.rs}`, `crates/mdx-launcher/src/{main.rs,loader.rs,splash.rs}`
- `scripts/{dist.bat,dist.sh}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **85개 통과, 실패 0** (`mdx-launcher` 경로 해석 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: 경고 0.
- 런타임 동적 로딩 스모크 테스트: `mdx.exe --version`, `mdx.exe --info AGENTS.md`, `mdx.exe --measure-mem 0.5` (`renderer=glow private_mb=104.96 working_set_mb=100.02`) 정상 통과.

### 인수인계 사항
- `12.5` 의 최종 `dist` 프로파일 빌드·용량 실측·zip 배포 검증은 Phase 13~15 및 언어 선택 창 점검 완료 후 일괄 검증한다.
- 다음 작업 단위: **Phase 13 (별도 설정 창 OS 뷰포트 전환 및 기본 글꼴 설정)**.

---

## 2026-12-06 — 추가 요구사항 4건 분석 및 계획 수립 (Phase 12 ~ Phase 15)

### 작업 내용
1. **`AGENTS.md`, `PLAN.md`, `HISTORY.md` 및 현행 코드베이스 점검 (`12.0`)**:
   - 현행 단일 바이너리(`crates/mdx-app`), 내부 플로팅 설정 창(`app.rs`), 글꼴 로더(`fonts.rs`, `config.rs`), 배포 스크립트(`scripts/dist.bat`, `scripts/dist.sh`), 문법 강조(`mdx-syntax`, `mdx-core::language`) 구조를 확인하여 추가 요구사항 4건의 설계 및 단계별 계획을 수립.
2. **`PLAN.md` 갱신**:
   - §1 목표 요약 표, §2 아키텍처(설계 원칙 7, `mdx-launcher` + `mdx-app` `cdylib` 의존 구조, 디렉터리 구조, 기술 스택), §5 위험 요소와 대응에 신규 설계 반영.
   - §3 단계별 계획에 **Phase 12**(주 구현 동적 라이브러리 분리 및 로딩 스플래시), **Phase 13**(별도 설정 창 전환 및 기본 글꼴 설정), **Phase 14**(Windows 전용 `.md` 기본 프로그램 등록), **Phase 15**(SQL 문법 강조 지원) 세부 체크리스트 추가 (`12.0` 완료 체크).
3. **`HISTORY.md` 갱신**:
   - 최상단 「결정 필요 사항 (미결)」 절에 `D-17` ~ `D-20` 과 각각의 추천안 정리.

### 변경 파일
- `PLAN.md`
- `HISTORY.md`

### 검증
- `PLAN.md` 의 단계별 번호, 크레이트 구성, 위험 요소 대응 및 `HISTORY.md` 의 최신순 기록/결정 사항 작성 규칙 준수 확인.

### 인수인계 사항
- 사용자에게 **결정 필요 사항 `D-17` ~ `D-20` (추천안 A)** 확정 여부를 확인받은 뒤 `⏸` 표시를 해제하고 **Phase 12 → Phase 13 → Phase 14 → Phase 15** 순서로 구현 및 검증을 진행하면 된다.
- Phase 12 구현 시 주의점:
  - 임포트 라이브러리 정적 링크가 아닌 런타임 명시적 동적 로딩(`LoadLibraryExW` / `dlopen`)을 써야 스플래시 이미지가 라이브러리 로딩 **중**에 즉시 표시된다.
  - `mdx-app` 은 단위/통합 테스트 유지를 위해 `crate-type = ["cdylib", "rlib"]` 로 구성하고, `mdx-launcher`(`[[bin]] name = "mdx"`)는 `mdx-app` 을 Cargo 의존성에 넣지 않아야 실행 파일 용량이 수백 KB로 유지된다.
  - `scripts/dist.bat`, `scripts/dist.sh`, `.github/workflows/ci.yml` 모두 실행 파일과 동일 폴더에 `mdx_app.dll` / `libmdx_app.so` 가 위치하도록 함께 갱신해야 한다.

---

## 2026-12-06 — 배포 패키지(Windows x64/ARM64), 라이선스·리소스·CI 및 사용자 설명서 완성 (Phase 11)

### 작업 내용
1. **라이선스 및 제3자 고지 (`11.5`)**:
   - MIT `LICENSE` 추가.
   - `scripts/gen_notices.ps1` (`cargo metadata --format-version 1`) 작성 및 `THIRD_PARTY_NOTICES.md` 생성(Visual Studio Code MIT 고지 + 520개 의존 크레이트 목록; 필수 GPL/LGPL 크레이트 없음 확인).
2. **실행 파일 리소스 및 데스크톱 메타데이터 (`11.6`)**:
   - `crates/mdx-app/build.rs`: Windows 대상 빌드 시 32x32 아이콘(`mdx.ico`) + `VERSIONINFO` 리소스 자동 생성 및 `rc.exe` 링크 연결.
   - `assets/mdx.desktop`: Linux 데스크톱 엔트리 추가, `scripts/dist.sh` / `scripts/dist.bat` 가 `docs/` 및 `.desktop` 도 함께 패키징하도록 갱신.
3. **CI 및 문서 (`11.3`, `11.7`, `11.8`)**:
   - `.github/workflows/ci.yml`: Windows x64, Windows ARM64, Linux x86-64 (GUI/CUPS 패키지 설치 포함), Linux ARM64 → Windows ARM64 (`cargo-xwin`) 워크플로 작성.
   - `docs/USER_GUIDE.md` 작성 및 `README.md` 를 현재 구현 사양에 맞게 최신화.

### 변경 파일
- `LICENSE`, `THIRD_PARTY_NOTICES.md`, `README.md`
- `crates/mdx-app/build.rs`, `assets/mdx.desktop`
- `scripts/{dist.bat,dist.sh,gen_notices.ps1}`
- `.github/workflows/ci.yml`
- `docs/USER_GUIDE.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **84개 통과, 실패 0**.
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo clippy --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`: Linux 조건부 컴파일 경로 포함 경고 0, 오류 0.
- `scripts\dist.bat x64`: `dist\mdx-0.1.0-windows-x86_64.zip` (`12,538,230` B) 생성 확인.
- `scripts\dist.bat arm64`: `dist\mdx-0.1.0-windows-arm64.zip` (`11,330,959` B) 교차 빌드 생성 확인 (`11.2`).
- 릴리스(`dist` 프로파일) 메모리 실측:
  - `--measure-mem 1.5`: `renderer=glow private_mb=109.81 working_set_mb=110.57`
  - `--bench-large 1024` (1GB, 13,421,774줄): `elapsed_s=8.15 peak_private_mb=35.57 peak_working_set_mb=41.75` (512MB 이내).
- 미실행 항목 안내: `11.3`(실제 Linux 환경 링크/실행) 은 로컬 WSL VM 기동 타임아웃(`CreateVm ERROR_TIMEOUT`)으로, `11.4`(실제 Linux ARM64 호스트 `cargo-xwin`) 는 해당 호스트 미보유로 미실행(`.github/workflows/ci.yml` 에서 실행되도록 구성함).

### 인수인계 사항
- 로컬 Windows 환경에서 검증 가능한 모든 Phase(0~10 전체, Phase 11 중 `11.1`, `11.2`, `11.5`~`11.8`) 완료. 원격 저장소 푸시 시 `.github/workflows/ci.yml` 에서 `11.3` / `11.4` 자동 검증을 확인하면 됨.

## 2026-12-06 — 선언형·WASM 코드 확장 런타임 및 확장 관리 UI 구현 (Phase 10)

### 작업 내용
1. **`mdx-core::language` 동적 언어 오버레이 (`10.2`)**:
   - `set_custom_languages`, `all_languages` 및 인터닝 캐시를 추가해 확장 확언(언어 ID/확장자/파일명)이 파일 열기·언어 선택 창에 즉시 반영되도록 구성.
2. **`mdx-ext-host` WASM 런타임 및 선언형 로더 (`10.2`, `10.3`, `10.4`)**:
   - `wasm_runtime.rs`: 순수 Rust `wasmi 2.0.5` (`portable-dispatch`, `validate`) 기반 샌드박스 호스트 구현. `"mdx"` 호스트 ABI(`mdx_notify`, `mdx_log`, `mdx_get_text_len`, `mdx_get_text`, `mdx_replace_range`, `mdx_get_command`, `mdx_get_args`, `mdx_set_result`, `mdx_execute_command`) 제공 (`wasmi` 2.0.5 `Caller::get_export` 이슈 우회를 위해 인스턴스 생성 직후 `guest_memory` 핸들 직접 보관).
   - 메모리·실행 시간 제한: 모듈별 `MAX_EXT_MEMORY_BYTES` (8MB), 전체 `BudgetKind::Extensions` (32MB) 예약, 명령당 `MAX_EXT_FUEL` (5,000,000 명령어) 연료 제한.
   - `lib.rs`: `discover_all` 및 `load_contributions` 로 언어/문법(`.sublime-syntax`)/테마(TOML)/단축키/WASM 모듈 로드 및 경로 탈출(`..`) 차단.
3. **`mdx-app` 확장 UI 및 적용 (`ext_ui.rs`, `app.rs`, `state.rs`, `main.rs`, `10.2`, `10.5`)**:
   - 문법 강조(`SyntaxEngine::register_custom_syntax`), 확장 커스텀 테마(`AppConfig::custom_theme`), 확장/사용자 단축키 매칭(`match_custom_shortcut`), WASM 커맨드 `CommandRegistry` 동적 등록/해제(MCP 노출 자동 연동), 사이드바 확장 관리 패널(사용/사용 안 함 토글, 다시 불러오기, 메모리 예산 표시, 오류 보고) 연결.
4. **가이드 및 예제 (`10.6`)**:
   - `docs/EXTENSIONS.md` 확장 개발 가이드 작성.
   - `extensions/example-wasm-wordcount/` (`extension.toml`, `wordcount.wat`, `wordcount.wasm`) WASM 코드 확장 예제 추가.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`wasmi 2`, dev-dep `wat 1`)
- `crates/mdx-core/src/language.rs`
- `crates/mdx-ext-host/Cargo.toml`, `crates/mdx-ext-host/src/{lib.rs,wasm_runtime.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,ext_ui.rs}`
- `extensions/example-wasm-wordcount/{extension.toml,wordcount.wat,wordcount.wasm}`
- `docs/EXTENSIONS.md`, `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **84개 통과, 실패 0** (`mdx-ext-host` WASM 호스트 API/연료 제한 테스트 + `mdx-app` 선언형/WASM 예제 실행/비활성화 통합 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 11 (배포 및 품질 — MIT `LICENSE`, `THIRD_PARTY_NOTICES.md` 갱신, Windows 아이콘/버전 리소스 및 Linux `.desktop`, CI 워크플로, 사용자 설명서, `dist.bat` / `dist.sh` 배포 및 크로스 빌드 검증)**.

## 2026-12-06 — 로컬 MCP stdio 서버·헤드리스 모드·리소스 및 파괴적 커맨드 확인 구현 (Phase 9)

### 작업 내용
1. **`mdx-mcp` stdio JSON-RPC 2.0 서버 (`9.3`, `9.5`, `9.6`)**:
   - `McpSession`: `initialize` (`2024-11-05`), `ping`, `notifications/*` 무응답 처리, `tools/list`, `tools/call` (sanitize 이름 → 원본 커맨드 ID 역매핑), `resources/list`, `resources/read` 구현.
   - `IpcBackend`: 실행 중인 `mdx` 의 사용자 전용 로컬 IPC(`mdx_core::ipc`, `MDX_IPC_ENDPOINT` 격리 테스트 지원) 로 중계하며, 미실행 시 `mcp_auto_launch` / `--headless` 에 따라 GUI 자동 실행 후 실패 시 `mdx --headless-mcp` 폴백 또는 직접 헤드리스 자식 프로세스 기동·종료.
2. **`mdx-app` MCP 연동·헤드리스·확인 모달 (`9.2`, `9.4`, `9.5`, `9.6`, `9.7`)**:
   - `state.rs`: 모든 MCP 노출 커맨드에 JSON `args_schema` 점검·보완(`edit.find`, `edit.replace` 포함) 및 검증 테스트 추가. 열린 문서 본문 리소스(`mdx://tab/{id}`, 대용량 2MB 상한) + `mdx://workspace/info` 제공.
   - `app.rs`: `mcp.listResources` / `mcp.readResource` IPC 핸들러, `mcp_confirm_destructive` 활성화 시 파괴적 커맨드 실행 전 확인 모달("실행 허용 / 거부") 및 설정 UI 토글 추가.
   - `main.rs`: `mdx --headless-mcp` 모드 구현(대화상자가 필요한 커맨드만 거부, 파일/검색/Git/편집/PDF 등 UI 불필요 커맨드 직접 처리).
3. **문서 (`9.8`)**:
   - `docs/MCP_SETUP.md`: Claude Desktop, VS Code, Cursor 설정 예시, `--headless` 사용법, 리소스/도구 점검표 작성.

### 변경 파일
- `crates/mdx-core/src/ipc.rs`
- `crates/mdx-mcp/Cargo.toml`, `crates/mdx-mcp/src/{lib.rs,main.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs}`
- `docs/MCP_SETUP.md`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **80개 통과, 실패 0** (`mdx-mcp` JSON-RPC/IPC 왕복 4개 + `mdx-app` MCP 스키마/리소스 검사 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- 실제 프로세스 스모크 테스트: `mdx-mcp.exe --headless` 가 `mdx.exe --headless-mcp` 를 기동해 `initialize` → `tools/list` → `resources/list` 응답 정상 확인.

### 인수인계 사항
- 다음 작업 단위: **Phase 10 (확장 기능 — 선언형 기여(언어·문법·테마·단축키) 적용, `wasmi` WASM 코드 확장 런타임 및 호스트 API, Extensions 예산/연료 제한, 확장 관리 UI, 개발 가이드 및 예제)**.

## 2026-12-06 — Git 소스 제어, Diff·헝크 스테이징, 기록 비교 및 Blame 구현 (Phase 8)

### 작업 내용
1. **`mdx-core` 커맨드 확장**:
   - `command::ids` 에 `git.stageAll`, `git.unstageAll`, `git.stageHunk`, `git.revertHunk`, `git.renameBranch`, `git.deleteBranch`, `git.sync`, `git.stashApply`, `git.stashPop`, `git.stashDrop`, `git.fileHistory`, `git.compareCommit`, `git.blame`, `git.resolveConflict`, `git.init`, `git.clone` ID 추가.
2. **`mdx-git` 핵심 기능 구현 (`8.2` ~ `8.16`)**:
   - `cli.rs`: Git 버전 검사(`MIN_GIT_VERSION = 2.25.0`, 미설치/구버전 오류 처리), `run_with_stdin` (`git apply` 파이프 전달), 파일/폴더 기준 저장소 루트·`.git` 경로(`--absolute-git-dir`) 탐색.
   - `diff.rs`: `parse_unified_diff`, 나란히(Side-by-Side) 정렬(`to_side_by_side`), 편집기 여백 변경 표시 계산(`gutter_marks_from_diff`), 단일 헝크 및 선택 줄 범위 패치 생성(`build_hunk_patch`, `build_selection_patch`).
   - `ops.rs`: 스테이징/취소/버리기, 커밋(amend·stageAll), 브랜치 관리(목록/체크아웃/생성/이름변경/삭제), 원격 작업(fetch/pull/push/sync), 스태시(저장/적용/꺼내기/삭제), 커밋·파일 기록 + 선택 버전 비교(`diff_commit_against_working` / `diff_commit_against_parent` / `diff_between_commits` / `show_file_at_commit`), Blame(`git blame --line-porcelain`), `init`/`clone`, 병합 충돌 블록 탐지 및 수락(`Current`/`Incoming`/`Both`).
3. **`mdx-app` UI 및 감시 연동 (`git_ui.rs`, `app.rs`, `state.rs`)**:
   - 사이드바 Git 패널(변경/브랜치/스태시/기록 하위 탭), 상태 표시줄 브랜치·ahead/behind 배지, `.git/index`/`HEAD` 변경 감시 디바운스(300ms), 편집기 여백 변경 줄 표시(Windows `\\?\` 접두사 정규화 포함), 병합 충돌 상단 배너, 나란히/인라인 Diff·선택 줄 패치 적용 모달, Blame 모달, 설정의 자동 fetch 주기 연결.
   - 전체 Git 커맨드를 `CommandRegistry<AppState>` 에 등록 (팔레트/MCP 공용).

### 변경 파일
- `crates/mdx-core/src/command.rs`
- `crates/mdx-git/Cargo.toml`, `crates/mdx-git/src/{lib.rs,cli.rs,diff.rs,ops.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,git_ui.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **78개 통과, 실패 0** (`mdx-git` Diff/선택 패치/충돌 해결/임시 저장소 종단 테스트 8개 + `mdx-app` Git 커맨드·여백 마크·버전 비교·Blame 통합 테스트 `git_commands_handle_status_commit_history_compare_and_conflict` 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 9 (로컬 MCP 서버 — `mdx-mcp` stdio JSON-RPC 서버, `initialize`/`tools/list`/`tools/call`/`resources/list`/`resources/read`, 미실행 시 자동 실행/헤드리스 폴백, 파괴적 커맨드 확인 옵션, 클라이언트 설정 문서)**.

## 2026-12-06 — A4 인쇄 미리보기, PDF 내보내기 및 OS 프린터 출력 구현 (Phase 7)

### 작업 내용
1. **`mdx-print` 확장 (`7.4`, `7.5`, `7.6`)**:
   - `scene.rs`: 페이지별 벡터/텍스트/래스터 이미지 그리기 명령(`PrintColor`, `PrintDrawCmd`, `PrintPage`) 정의.
   - `pdf.rs`: `PdfPrintBackend` (`krilla 0.8`) 구현 — 시스템 한글/고정폭 폰트 탐색 임베드 및 A4 `PageSettings` 기준 PDF 파일/바이트 생성(`export_to_file`).
   - `printer.rs`: Windows (`PrintDlgW` + GDI `StartDocW`/`StretchDIBits`/`TextOutW` + `winspool`) 및 Linux CUPS (`lpstat`/`lp` 임시 PDF 스풀) 백엔드 구현.
2. **`mdx-app` 인쇄 브리지 및 UI (`7.2`, `7.3`, `7.7`)**:
   - `print_bridge.rs`: `build_print_pages` 로 A4 본문 폭 재-레이아웃 → `paginate` 페이지 분할 → `PrintPage` 생성. 어두운 테마 사용 중에도 항상 `Theme::builtin_light()` 및 `DiagramTheme::Light`(흰 바탕/어두운 잉크) 적용.
   - `show_print_preview_modal`: 페이지 경계·여백·자동 삽입 공백 미리보기, 페이지 이동, PDF 내보내기, 프린터 인쇄 버튼 연결.
   - `app.rs` / `state.rs`: `markdown.print` (`Ctrl+P`), `markdown.exportPdf` 커맨드 및 파일 메뉴 등록.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`krilla 0.8` 추가)
- `crates/mdx-print/Cargo.toml`, `crates/mdx-print/src/{lib.rs,scene.rs,pdf.rs,printer.rs}`
- `crates/mdx-app/src/{main.rs,state.rs,app.rs,print_bridge.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **73개 통과, 실패 0** (`mdx-print` A4 PDF 생성 테스트 11개 + `mdx-app` 다중 페이지 분할/Mermaid/PDF 내보내기 통합 테스트 `builds_multipage_a4_and_exports_pdf` 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- 비고: 물리/가상 프린터 다이얼로그(Windows GDI `PrintDlgW`) 및 Linux CUPS `lp` 실행 경로는 컴파일 검증 완료 (헤드리스 테스트 환경에서는 PDF 생성 경로까지 자동 검증).

### 인수인계 사항
- 다음 작업 단위: **Phase 8 (Git — VS Code 벤치마킹 기반 소스 제어, Diff, 에디터 여백 변경 줄, 헝크 스테이징, 브랜치/원격/스태시, 병합 충돌 해결, 커밋/파일 기록 및 비교, Blame, init/clone, 버전 체크)**.

## 2026-12-06 — 순수 Rust Mermaid 도표 렌더링 및 캐시 구현 (Phase 6)

### 렌더러 크레이트 평가 (6.1)
| 후보 | 버전/라이선스 | 지원 도표 | 장점 | 비고 |
|---|---|---|---|---|
| **`mermaid-rs-renderer`** (채택) | `0.3.1` / MIT | flowchart, sequence, class, state, er, pie, xychart, quadrant, gantt, timeline, journey, mindmap, gitGraph 등 | 순수 Rust, `default-features = false` 시 불필요한 CLI/중복 의존성 제외 가능, 경량·빠른 SVG 생성, 테마 색상 커스터마이즈 지원 | `resvg 0.50` 과 조합해 화면 래스터/PDF 벡터 공용 사용 |
| `merman` | `0.12.0` / MIT OR Apache-2.0 | parity 지향 다수 | 기능 범위 넓음 | 41개 피처/대형 의존 트리, 빌드/크기 부담 |
| `mmdflux` | `2.6.1` / MIT | flowchart 등 중심 | ASCII/SVG 출력 | 지원 도표 범위가 `mermaid-rs-renderer` 대비 좁음 |

→ **`mermaid-rs-renderer` (`default-features = false`) + `resvg 0.50`** 채택.

### 작업 내용
1. **`mdx-mermaid` (`6.2` ~ `6.5`)**:
   - `PureRustMermaidRenderer` (`DiagramRenderer` 트레이트 구현): SVG 생성 및 한글 시스템 폰트 폴백 지정, `DiagramTheme::Light` / `Dark` 색상표 적용.
   - `rasterize_svg`: 공유 `OnceLock<usvg::fontdb::Database>` + `resvg 0.50` 로 슈퍼샘플링 래스터화(최대 변 2400px 제한).
   - `MermaidCache`: `(원문 해시, 테마, 양자화 폭)` 키 기반 LRU 캐시, `BudgetKind::Mermaid` (32MB) 예산 준수.
2. **`mdx-app` 문서 모드 연결**:
   - `markdown_view.rs` 에서 `LayoutItem::Mermaid` 블록을 캐시된 텍스처로 렌더링, 문법 오류/미지원 도표는 원문 코드 블록 + 오류 메시지 표시.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`mermaid-rs-renderer`, `resvg` 추가)
- `crates/mdx-mermaid/Cargo.toml`, `crates/mdx-mermaid/src/lib.rs`
- `crates/mdx-app/src/{state.rs,app.rs,markdown_view.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **71개 통과, 실패 0** (`mdx-mermaid` flowchart/sequence SVG+래스터, 테마, 오류 폴백 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- `CachedMermaid.svg` 를 보관하고 있으므로 Phase 7 PDF 출력에서도 벡터 또는 고해상도 이미지로 재사용 가능하다.
- 다음 작업 단위: **Phase 7 (`mdx-print`: A4 본문 폭 배치 변환, 인쇄 미리보기, PDF 내보내기, Windows GDI 인쇄, Linux CUPS `lp`, 인쇄용 흰 바탕 테마)**.

---

## 2026-12-06 — Markdown 문서 모드 및 공용 배치 엔진 구현 (Phase 5)

### 작업 내용
1. **`mdx_markdown::ast` (`5.2`)**:
   - `pulldown-cmark 0.13` 으로 CommonMark + GFM(표, 작업 목록, 취소선, 자동 링크, 각주) + YAML/Plus front matter 숨김 + 제한된 안전 HTML(`<br>`, `<img>`, `<details>/<summary>`, `<sub>/<sup>`, `<kbd>`) 파싱.
2. **`mdx_markdown::layout` (`5.3`, `5.4`)**:
   - 화면/A4 인쇄 공용 문서 배치 엔진(`layout_markdown`): 한글 음절/영문 단어 단위 줄 나눔(`wrap_runs`), 제목 앵커 슬러그, 목록/인용/표/수평선/각주, 코드 블록 문법 강조(`mdx-syntax`), `to_block_metrics()` 변환.
   - `ImageCache`: 로컬 이미지를 표시 폭 이하로 축소 디코딩하고 `BudgetKind::DocumentRender`(64MB) LRU 예산 내에서 캐싱. 원격 이미지(`http`/`https`)는 D-16 에 따라 기본 차단.
3. **`mdx-app` 문서 모드 UI (`5.1`, `5.5` ~ `5.8`)**:
   - 우측 상단 「문서 / 텍스트」 탭 UI(md 파일은 문서 모드로 시작), `PieceTable::generation()` 기반 즉시 재파싱·재배치.
   - 편집 불가(읽기 전용) + `Label::selectable(true)` 로 텍스트 선택/복사, 밝은/어두운 테마 색상 연동.
   - 외부 링크(`http`/`https`/`mailto` → 시스템 브라우저), 상대 경로 `.md` 링크(에디터 탭 열기), `#앵커` 스크롤 이동 구현.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`pulldown-cmark`, `image` 추가)
- `crates/mdx-markdown/Cargo.toml`, `crates/mdx-markdown/src/{lib.rs,ast.rs,layout.rs}`
- `crates/mdx-core/src/buffer.rs` (`generation()` 추가)
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/{main.rs,platform.rs,document.rs,state.rs,app.rs,markdown_view.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **69개 통과, 실패 0** (`mdx-markdown` 파싱/한글 줄바꿈/이미지 축소 예산 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 6 (`mdx-mermaid`: 순수 Rust Mermaid 렌더러 후보 평가 → SVG 생성 + `resvg` 래스터화 + `BudgetKind::Mermaid` 캐시 + 오류 폴백 + 테마 색상)**.

---

## 2026-12-06 — syntect 문법 강조, 추가 언어 정의 및 지연 로딩 완료 (Phase 4)

### 작업 내용
1. **`mdx-syntax` (`4.1`, `4.3`, `4.4`, `4.6`)**:
   - `syntect 5.3` (`default-fancy`, 순수 Rust `fancy-regex`) 연결 및 `map_scope_stack` (VS Code 테마 기준 17종 `TokenKind` 매핑).
   - `SyntaxEngine`: 언어별 지연 로딩(사용하지 않는 문법은 컴파일하지 않음) + 확장 기능의 `.sublime-syntax` 동적 등록(`register_custom_syntax`) 지원.
   - `DocumentHighlighter`: `CHECKPOINT_INTERVAL_LINES`(256줄) 체크포인트, 편집 시 `invalidate_from` 으로 이후 줄만 재계산, `BudgetKind::Highlight`(32MB) LRU 캐시, `HIGHLIGHT_FULL_FILE_LIMIT_BYTES`(8MB) / `MAX_HIGHLIGHT_LINE_BYTES`(20,000B) 제한 준수.
2. **추가 문법 정의 (`4.2`)**:
   - `assets/syntaxes/` 에 MIT 라이선스로 자체 작성한 `.sublime-syntax` 6종(TypeScript, TOML, Kotlin, Dockerfile, PowerShell, INI/Properties) 내장.
3. **`mdx-app` 연결 (`4.5`)**:
   - `DocumentTab::highlighter` 와 `editor_widget` 의 `LayoutJob` 스팬 렌더링 연결, 상태 표시줄 언어 클릭 시 `VIEW_SET_LANGUAGE` 로 즉시 문법 전환.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`syntect` 추가)
- `assets/syntaxes/{typescript,toml,kotlin,dockerfile,powershell,ini}.sublime-syntax`
- `crates/mdx-syntax/Cargo.toml`, `crates/mdx-syntax/src/lib.rs`
- `crates/mdx-app/src/{document.rs,state.rs,editor_widget.rs,app.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **66개 통과, 실패 0** (`mdx-syntax` 지연 로딩·추가 문법 6종·체크포인트 무효화 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.

### 인수인계 사항
- 다음 작업 단위: **Phase 5 (`mdx-markdown`: `pulldown-cmark` 파싱, 문서 배치 모델, 한글 줄 나눔/표/목록/인용/코드블록/작업목록/각주, 로컬 이미지, 링크 이동, 선택/복사, 문서/텍스트 탭 전환)**.

---

## 2026-12-06 — 대용량 파일 블록 캐시, 스트리밍 변환·저장·검색 및 1GB 회귀 검증 (Phase 3)

### 작업 내용
1. **`mdx_core::large_file` (`3.1` ~ `3.5`)**:
   - `BlockCachedSource`: 위치 지정 읽기(`seek_read` / `read_at`) + 256KB LRU 블록 캐시(`BudgetKind::LargeFileBlocks` 32MB 예산 준수) + 외부 파일 수정 감지(`validate_unchanged` → `SourceChanged`).
   - 백그라운드 스레드 `SparseLineBuilder` 로 희소 줄 인덱스(256줄 간격)를 비동기 구축, 완료 전 상태 표시줄 `"줄 수 계산 중…"` 표시 후 자동 갱신(`sync_background_index`).
   - `stream_decode_to_temp_utf8`: 비 UTF-8 대용량 파일을 열 때 임시 UTF-8 파일로 스트리밍 변환(`Drop` 시 정리).
   - `stream_save_piece_table`: 피스 테이블을 스트리밍으로 대상 캐릭터셋 인코딩 → 임시 파일 → 원자적 교체(Windows 잠금 재시도 포함).
   - `stream_find_in_buffer`: 8KB 겹침 창(overlap)으로 256KB 단위 대용량 파일 스트리밍 검색.
2. **긴 줄 가로 가상화 (`3.6`)**:
   - `PieceTable::read_line_window` 및 `editor_widget.rs` 의 8KB 가로 창 가상화로 수 MB 한 줄 파일에서도 화면에 보이는 창만 디코딩/레이아웃.
3. **1GB 메모리 회귀 측정 도구 (`3.7`)**:
   - `mdx --bench-large [MB]` 추가 (임시 1024MB 한글+영문 파일 생성 → 열기 → 1,342만 줄 인덱싱 → 스크롤 → 편집 → 스트리밍 찾기 → 스트리밍 저장).

### 메모리 회귀 실측 (`mdx --bench-large 1024`, Windows x64)
- `open`: Private 2.05 MB / WorkingSet 8.17 MB
- `indexed` (13,421,774줄): Private 3.05 MB / WorkingSet 9.19 MB
- `scroll`: Private 4.59 MB / WorkingSet 10.79 MB
- `edit_and_find`: Private 35.46 MB / WorkingSet 41.93 MB
- `stream_save`: Private 35.46 MB / WorkingSet 41.99 MB
- 전체 소요 6.99초, **최대 Private 35.46 MB / WorkingSet 41.99 MB** (glow GUI 기본 106 MB 와 합산해도 ~142 MB 로 512 MB 상한 대비 여유).

### 변경 파일
- `crates/mdx-core/src/{lib.rs,buffer.rs,large_file.rs}`
- `crates/mdx-app/src/{document.rs,state.rs,app.rs,editor_widget.rs,main.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **63개 통과, 실패 0** (`large_file` LRU/인덱싱/EUC-KR 스트리밍 테스트 2건 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo run -p mdx-app -- --bench-large 1024`: 512MB 이하 통과.

### 인수인계 사항
- 다음 작업 단위: **Phase 4 (`mdx-syntax`: `syntect` 연결, 추가 문법 정의, 체크포인트 기반 증분 강조, 캐시 예산, 언어 수동 지정, 지연 로딩)**.

---

## 2026-12-06 — 기본 텍스트 편집기 GUI 및 캐릭터셋·줄바꿈 지원 완료 (Phase 1 & Phase 2)

### 작업 내용
1. **가상화 편집기 위젯 & 한글 IME (`editor_widget.rs`)**:
   - `ScrollArea::vertical().show_viewport` 로 화면에 보이는 줄만 `PieceTable::read_line` 으로 읽어 렌더링하고, 좌측 줄 번호 영역(`gutter`)은 가로 스크롤에 고정.
   - 마우스 클릭/드래그/더블클릭(단어)/트리플클릭(줄), 키보드 이동/선택, `Tab`/`Shift+Tab` 들여쓰기, 복사/잘라내기/붙여넣기, 검색 일치 강조.
   - `egui::ImeEvent::Preedit`/`Commit` 및 `IMEOutput::cursor_rect` 로 한글 조합 밑줄과 후보 창 위치 지정 구현.
2. **문서/앱 상태·커맨드·UI (`document.rs`, `state.rs`, `app.rs`, `fonts.rs`)**:
   - 새 파일/열기/원자적 저장(임시 파일 쓰기 + 동기화 + 교체), 다중 탭 및 미저장 경고 모달, 단축키(부록 A, `Ctrl+K O` 코드 포함), 커맨드 팔레트(`Ctrl+Shift+P`), 찾기/바꾸기/줄로 이동, 지연 로딩 파일 트리 사이드바, 폴더 내 전체 검색 사이드바, 공백 정리 도구 4종.
   - 밝은/어두운 테마 전환 및 OS 테마 연동, 폰트 로딩(`Consolas` + 사용자/번들 폰트 + `SystemFontProvider`), 다국어 리소스(`ko`/`en`), 설정 창 + 휴대용 모드(`mdx.portable`), `notify` 외부 파일 변경 감지 배너, 단일 인스턴스 IPC(`app.openPaths`).
3. **Phase 2 캐릭터셋 및 줄바꿈 UI**:
   - 상태 표시줄 캐릭터셋 클릭/메뉴를 통한 「다른 캐릭터셋으로 다시 열기」(수정 중 경고 배너) 및 「캐릭터셋 지정 저장」(표현 불가 문자 줄/열 안내 후 `'?'` 치환 또는 취소 선택).
   - U+FFFD 디코딩 손실 알림 배너, `GetUserDefaultLocaleName` / `LC_ALL`/`LANG` 기반 `region_hint`, 상태 표시줄 클릭/커맨드 줄바꿈 변환(LF ↔ CRLF).

### 변경 파일
- `crates/mdx-app/Cargo.toml`, `crates/mdx-app/src/{main.rs,platform.rs,fonts.rs,document.rs,editor_widget.rs,state.rs,app.rs}`
- `crates/mdx-markdown/src/lib.rs`, `crates/mdx-core/src/{encoding.rs,lines.rs,ipc.rs}`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test --workspace`: **61개 통과, 실패 0** (`mdx-app` 커맨드 통합 테스트 포함).
- `cargo clippy --workspace --all-targets -- -D warnings`: 경고 0, 오류 0.
- `cargo run -p mdx-app -- --info AGENTS.md`: 정상 출력 확인.
- `cargo run -p mdx-app -- --measure-mem 1.0`: `renderer=glow private_mb=106.14 working_set_mb=101.90`.

### 인수인계 사항
- `EditorDrawOptions::highlight_line` 과 `gutter_mark` 콜백이 준비되어 있으므로 Phase 4(syntect) 와 Phase 8(Git 변경 표시)에서 위젯을 수정하지 않고 바로 연결 가능하다.
- 다음 작업 단위: **Phase 3 (대용량 파일: 블록 캐시 `BlockCachedSource`, 희소 줄 인덱스 백그라운드 계산, 비 UTF-8 임시 변환, 스트리밍 저장/찾기, 긴 줄 가로 가상화, 1GB 메모리 회귀 측정)**.

---

## 2026-12-06 — 다국어 리소스, 설정/휴대용 모드, 검색, 로컬 IPC 코어 구현

### 작업 내용
1. `mdx_core::i18n`: `UiLanguage`(한국어/영어), `I18nCatalog`(내장 `assets/i18n/{ko,en}.toml` 파싱, 누락 키 폴백, 자리 표시자 포맷) 구현.
2. `mdx_core::config`: `AppConfig`(TOML 원자적 저장/불러오기), `AppPaths`(`mdx.portable` 감지 시 휴대용 모드 `mdx-data/`, 일반 모드 `%APPDATA%\MDX` / `~/.config/mdx`) 구현.
3. `mdx_core::search`: `SearchOptions`(대소문자 구분, 단어 단위, 정규식), `find_all_in_str`, `replace_all_in_str`, `search_folder`(이진 파일 및 `.git`/`target`/`node_modules` 제외) 구현.
4. `mdx_core::ipc`: Windows 명명 파이프(`CreateNamedPipeW` + `PIPE_REJECT_REMOTE_CLIENTS`) 및 Unix 도메인 소켓(`0600`) 기반 JSON-line IPC 서버/클라이언트 구현 (1.16 단일 인스턴스 및 Phase 9 MCP 공용).
5. `mdx_core::command::ids`: 공백 정리(`trimLineEnds`, `trimDocument`, `trimTrailingWhitespace`, `normalizeWhitespace`), 폴더 검색(`findInFiles`), 줄바꿈 변환, 사이드바/설정 커맨드 ID 추가.

### 변경 파일
- `Cargo.toml`, `Cargo.lock` (`regex`, `rfd`, `notify` 추가)
- `crates/mdx-core/Cargo.toml`, `crates/mdx-app/Cargo.toml`
- `crates/mdx-core/src/{lib.rs,command.rs,theme.rs,i18n.rs,config.rs,search.rs,ipc.rs}`
- `HISTORY.md`

### 검증
- `cargo test -p mdx-core`: **36개 통과, 실패 0** (IPC 명명 파이프 왕복, 폴더 검색, 정규식 검색/치환, 휴대용 모드 설정, i18n 키 일치 검증 포함).

### 인수인계 사항
- 다음 작업 단위: `mdx-app` 에 커스텀 가상화 편집기 위젯, 한글 IME 조합/후보창 위치, 줄 번호, 상태 표시줄, 파일 열기/원자적 저장, 탭, 단축키/팔레트, 찾기/바꾸기, 테마, 파일 감시, 파일 트리 사이드바 연결 (Phase 1 완료).

---

## 2026-12-06 — GUI 프로토타입(glow/wgpu), 한글 IME 및 메모리 실측 (Phase 1.1)

### 작업 내용
1. `mdx-app`: `eframe 0.38` (`glow` + `wgpu` + `system_fonts`) 기반 GUI 창 프로토타입 구현.
   - 기본 렌더러로 `glow`(OpenGL)를 시도하고, 초기화 실패 시 `wgpu`(DX12/Vulkan)로 자동 전환(`--renderer glow|wgpu` 지정 가능).
   - 릴리스 빌드에서 `windows_subsystem = "windows"` 를 적용하고 `--info`/`--git-status`/`--measure-mem` 등 콘솔 명령 시 `AttachConsole(ATTACH_PARENT_PROCESS)` 로 부모 콘솔에 연결(`platform.rs`).
   - `egui::ImeEvent::Preedit` / `Commit` 이벤트 추적 및 `egui_system_font_provider` 를 통한 시스템 한글 폰트 폴백 확인.
   - `K32GetProcessMemoryInfo` (Windows `private_usage` / `working_set_size`) 및 `/proc/self/smaps_rollup` + `/proc/self/status` (Linux PSS / VmRSS) 기반 `--measure-mem` 실측 기능 추가.
2. `assets/i18n/ko.toml`, `assets/i18n/en.toml` UI 문자열 리소스 파일 초안 생성.

### 메모리 실측 결과 (Windows x64, debug 빌드, `--measure-mem 1.5`)
- **glow (OpenGL)**: `private_mb = 105.81 MB`, `working_set_mb = 120.99 MB` → 512MB 상한 및 128MB 기본 예산 이내로 적합.
- **wgpu (DX12/Vulkan)**: `private_mb = 423.34 MB`, `working_set_mb = 244.35 MB` → 디버그 빌드 기준 메모리 점유가 커서 기본값으로는 부적합하며, OpenGL 미지원 환경용 폴백으로만 유지하는 D-01 결정을 검증함. (릴리스 빌드는 Phase 3.7 에서 재측정 예정)

### 변경 파일
- `crates/mdx-app/src/main.rs`, `crates/mdx-app/src/platform.rs`
- `assets/i18n/ko.toml`, `assets/i18n/en.toml`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo run -p mdx-app -- --renderer glow --measure-mem 1.5` 정상 실행 및 종료 확인 (`glow`: 105.81 MB / 120.99 MB).
- `cargo run -p mdx-app -- --renderer wgpu --measure-mem 1.5` 정상 실행 및 종료 확인 (`wgpu`: 423.34 MB / 244.35 MB).

### 인수인계 사항
- **D-01 검증 완료**: `glow` 를 기본 렌더러로 유지한다.
- 다음 작업 단위: Phase 1 핵심 기반(`mdx-core` i18n/config/search + 커스텀 가상화 편집기 위젯 1.3~1.19) 구현.

---

## 2026-12-06 — 피스 테이블 버퍼 및 공백 정리 도구 구현 (Phase 1.2)

### 작업 내용
1. `mdx_core::buffer`: `TextSource` 추상화, `SparseLineIndex`/`SparseLineBuilder`(256줄 간격 체크포인트, `\r`/`\n`/`\r\n` 경계 처리), `InMemorySource`, `PieceTable`(`TextBuffer` 구현, 연속 타자 합치기, `BudgetKind::Undo` 기반 실행 취소/다시 실행 스택, 스트리밍 `write_to`) 구현 및 단위 테스트 4종 추가.
2. `mdx_core::text_ops`: 양 끝 공백 제거(`trim_line_ends`, `trim_document_ends`, `trim_trailing_whitespace`) 및 비정상 공백 문자 치환(`normalize_abnormal_whitespace`) 구현 및 단위 테스트 2종 추가.
3. 루트 `Cargo.toml` 에 `eframe 0.38` (`glow` + `wgpu` + `system_fonts`) / `egui 0.38` 추가 및 `rust-version = "1.95"`, `license = "MIT"` 반영 (`cargo check -p mdx-app` 통과).

### 변경 파일
- `Cargo.toml`, `Cargo.lock`
- `crates/mdx-app/Cargo.toml`
- `crates/mdx-core/src/buffer.rs`, `crates/mdx-core/src/text_ops.rs`, `crates/mdx-core/src/lib.rs`
- `PLAN.md`, `HISTORY.md`

### 검증
- `cargo test -p mdx-core`: **30개 통과, 실패 0** (기존 24개 + 신규 6개).
- `cargo check -p mdx-app`: 경고 0, 정상 통과.

### 인수인계 사항
- `PieceTable` 은 `TextSource` 트레이트를 통해 Phase 3 `BlockCachedSource` 를 그대로 꽂을 수 있다.
- 다음 작업 단위: **Phase 1.1** (GUI 빈 창 + 한글 IME 검증 + 메모리 실측).

---

## 2026-12-06 — 결정 사항 D-01 ~ D-16 확정 및 추가 요구사항 반영 (Phase 0.10)

### 확정된 결정 (D-01 ~ D-16 + 기본값)
- **D-01 (GUI/렌더러)**: `egui/eframe` 채택, `glow`(OpenGL) 기본 + `wgpu`(DX12/Vulkan) 대체 지원.
- **D-02 (Markdown 렌더링)**: (A) 네이티브 렌더링(`pulldown-cmark` + 자체 배치 엔진, 화면/A4 인쇄 공용).
- **D-03 (Mermaid)**: (A) 순수 Rust Mermaid 렌더러 크레이트 평가 후 채택 + `resvg` 래스터화 / SVG 벡터 출력.
- **D-04 (인쇄)**: (A) 공통 A4 페이지 분할 → PDF 내보내기 + Windows GDI / Linux CUPS(`lp`).
- **D-05 (텍스트 버퍼/대용량)**: (A) 피스 테이블 + 2종 원본 저장소(`InMemory` ≤ 32MB, `BlockCached` > 32MB, 희소 줄 인덱스, 비 UTF-8 임시 UTF-8 스트리밍 변환).
- **D-06 (메모리 512MB 기준/강제)**: 측정 = Windows 개인 작업 집합 / Linux PSS, 강제 = (A) 내부 예산 관리(`BudgetTracker`) + 회귀 측정.
- **D-07 (문법 강조)**: (A) `syntect` (`fancy-regex`, 순수 Rust) + 추가 `.sublime-syntax` 정의(라이선스 확인).
- **D-08 (Git 연동)**: (A) 시스템 `git` CLI 호출, 사용자 credential helper 위임, `GIT_TERMINAL_PROMPT=0`, 로그인 UI 미지원.
- **D-09 (로컬 MCP)**: 에디터 로컬 IPC(Windows 명명 파이프 / Linux Unix 소켓) + `mdx-mcp` stdio 중계.
- **D-10 (써드파티 확장)**: (A) 선언형(`extension.toml`) + 코드형 WASM(`wasmi`).
- **D-11 (Linux ARM64 배포판 의미)**: (A) Linux ARM64 → Windows ARM64 교차 빌드(`cargo-xwin`).
- **D-12 (폰트)**: 시스템 한글/고정폭 폰트 우선 탐색 + OFL 한글 고정폭 폰트 대체 체인.
- **D-13 (UI 언어)**: 한국어 기본 + 영어, TOML 키-값 리소스 분리.
- **D-14 (라이선스)**: `MIT` (`LICENSE` 추가, `Cargo.toml` 기입, 제3자 고지 정리).
- **D-15 (제품/실행 파일 이름)**: 프로젝트 `MDX`, 실행 파일 `mdx` / `mdx-mcp`, `.mdx` 확장자 미연결.
- **D-16 (Markdown 범위)**: CommonMark + GFM + YAML front matter 숨김 + 제한된 안전 HTML, 원격 이미지 기본 차단.

### 작업 내용
1. `AGENTS.md` 의 추가 요구사항(git 기록 및 버전 비교, 양 끝 공백 제거, 비정상 공백 치환, 폴더 전체 검색)을 `PLAN.md` 에 반영(`1.18`, `1.19`, `8.13`, 목표 요약 13/14).
2. `PLAN.md` 의 `0.10` 완료 체크 및 각 Phase 의 `⏸` 해제.

### 변경 파일
- `AGENTS.md` (작업 단위 규칙 문구 갱신 포함)
- `PLAN.md`
- `HISTORY.md`

### 검증
- `cargo test --workspace` 기존 48개 테스트 통과 확인.

### 인수인계 사항
- 다음 작업 단위: **Phase 1.1** (`eframe` glow/wgpu 프로토타입, 한글 IME 입력 확인, 프로세스 메모리 실측).

---

## 2026-12-06 — 프로젝트 계획 수립 및 기본 구조 구축 (Phase 0)

### 작업 내용
1. **요구사항 분석 및 계획 문서**
   - `PLAN.md`: 요구사항↔단계 매핑, 아키텍처(설계 원칙·크레이트 구성·디렉터리·메모리 예산표·기술 스택),
     Phase 0~11 체크리스트, VS Code git 벤치마킹 매핑표, 위험 요소, 기본 단축키
   - `HISTORY.md`: 작성 규칙(새 내용은 항상 앞쪽), 결정 필요 사항 D-01~D-16 + 추천안
2. **Cargo 워크스페이스** (edition 2024, MSRV 1.85, resolver 3)
   - 빌드 프로필: `release`(thin LTO, strip), `dist`(fat LTO, 배포 스크립트용), 개발 빌드 시 의존성 opt-level 2
   - `.cargo/config.toml`: Windows MSVC 정적 CRT (VC++ 재배포 패키지 없이 실행)
   - GUI·렌더링 계열 의존성은 결정 전이므로 **넣지 않았다**. 외부 의존성: encoding_rs, chardetng, serde(+json), toml, thiserror, memchr
3. **크레이트 10개** (모든 상수/함수/트레이트/주요 반복문에 한국어 주석)
   - `mdx-core`
     - `encoding`: `Charset`(UTF-8/BOM, UTF-16 LE/BE ±BOM, 레거시), 탐지(BOM → BOM 없는 UTF-16 휴리스틱 → UTF-8 유효성 → chardetng, 표본 64KB),
       디코딩(BOM 제거, 오류 여부), 인코딩(표현 불가 문자 위치를 오류로 보고 / '?' 치환 버전 별도), 선택 가능 캐릭터셋 목록, 라벨 해석(cp949 등)
     - `lines`: 줄바꿈 종류 탐지, 블록 단위 스트리밍 줄 수 계산(CR/LF/CRLF, 블록 경계에 걸친 CRLF, UTF-16 홀수 바이트 경계 처리)
     - `language`: 약 50개 언어 표(VS Code 언어 ID 기준), 파일명 → 확장자 → 셔뱅 순 탐지
     - `file_info`: 상태 표시줄 정보, 고정 메모리(64KB + 1MB)로 파일 검사
     - `command`: 커맨드 레지스트리(메타데이터·JSON 인자 스키마·부작용 종류·MCP 노출 여부·기본 단축키), 내장 커맨드 ID 목록(`command::ids`)
     - `buffer`: `TextBuffer` 트레이트, `Position`/`Selection` (구현체는 Phase 1)
     - `theme`: 테마 모델(TOML), `TokenKind` 17종, 내장 light/dark 테마(`assets/themes`)
     - `memory`: 512MB 상한, 대용량 임계값 등 상수, 예산표, 스레드 안전 `BudgetTracker`
   - `mdx-syntax`: `LineHighlighter` 트레이트(줄 단위 + 상태 체크포인트 설계), `PlainHighlighter`
   - `mdx-markdown`: `ViewMode`(문서/텍스트), md 파일은 문서 모드로 시작
   - `mdx-mermaid`: `DiagramRenderer` 트레이트, 도표 종류 판별(`detect_kind`)
   - `mdx-print`: A4 `PageSetup`(pt 단위), **페이지 분할 알고리즘**(경계에 걸린 블록은 다음 페이지로 넘기고 공백 유지,
     큰 이미지 축소, 줄 경계 분할, 고아/과부 줄 방지, 제목 붙여 두기, 페이지 맨 위 간격 생략), `PrintBackend` 트레이트
   - `mdx-git`: `GitCli`(PATH 탐색, Windows 콘솔 창 숨김, `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`,
     `core.quotepath=false`), VS Code `GitStatusParser`/상태 분류 이식
   - `mdx-mcp`: 커맨드 → MCP 도구 정의(JSON, annotations 포함), 도구 이름 정규화, `mdx-mcp` 실행 파일(스텁)
   - `mdx-ext-api`: `extension.toml` 매니페스트 형식·검증(API 버전, ID 형식, 커맨드 ID 접두사 강제)
   - `mdx-ext-host`: 확장 폴더 탐색(오류 수집, ID 중복 처리)
   - `mdx-app`: 실행 파일 `mdx` — GUI 없음. 개발용 `--info <파일>`, `--git-status [폴더]`, `--version`, `--help`
4. **배포 스크립트**
   - `scripts/dist.bat [x64|arm64]`: 호스트 아키텍처 검사(x64 는 x64 PC 에서만, arm64 는 x64/ARM64 PC), rustup 타깃 설치,
     `--profile dist` 빌드, `cargo pkgid` 로 버전 추출, `dist\mdx-<버전>-windows-<arch>.zip` 생성(bsdtar, 없으면 PowerShell)
   - `scripts/dist.sh [linux-x64|windows-arm64]`: Linux x86-64 → `linux-x86_64.tar.gz`, Linux ARM64 → cargo-xwin 으로
     `windows-arm64.zip` 교차 빌드 (D-11 미결)
   - 배포판 구성: `mdx(.exe)`, `mdx-mcp(.exe)`, README.md, LICENSE(있으면), THIRD_PARTY_NOTICES.md, `extensions/`
5. 기타: `.gitignore`, `.gitattributes`(sh=LF, bat=CRLF), `README.md`, `THIRD_PARTY_NOTICES.md`(VS Code MIT 고지),
   예제 확장 `extensions/example-hello/extension.toml`

### 조사 내용 (근거)
- VS Code `extensions/git/src/` 파일 목록을 GitHub API 로 확인 → PLAN.md §4 매핑표 작성.
  `git.ts` 의 `GitStatusParser`, `repository.ts` 의 상태 분류 switch, `api/git.d.ts` 의 `Status` 를 직접 읽고 이식.
  VS Code 는 상태 조회에 `git status -z -uall`, 로그에 `-c i18n.logOutputEncoding=UTF-8` 를 사용.
- 순수 Rust Mermaid 렌더러 후보 검색: merman, mermaid-rs-renderer, ariel-rs, mmdflux, rusty-mermaid, mermaid-rs (D-03)
- encoding_rs 는 UTF-16 인코더를 제공하지 않고(출력 인코딩이 UTF-8 로 바뀜), `encode()` 는 표현 불가 문자를 `&#NNNN;` 으로
  바꾸므로 편집기에 부적합 → `encode_from_utf8_to_vec_without_replacement` 로 직접 처리.
- chardetng 1.0 API: `EncodingDetector::new(Iso2022JpDetection)`, `guess(tld, Utf8Detection)`.

### 검증
- `cargo test --workspace`: **48개 통과, 실패 0** (Windows x64, rustc 1.99.1)
- `cargo clippy --workspace --all-targets`: 경고 0 (deprecated `fetch_update` 는 MSRV 호환 CAS 루프로 교체)
- `mdx --info AGENTS.md ...` / `mdx --git-status .` 실행 확인 (한글 출력, CRLF/LF 판정, 그룹 분류 정상)
- `scripts\dist.bat` (인자 생략 → x64) 실행 → `dist\mdx-0.1.0-windows-x86_64.zip` 생성
  (mdx.exe, mdx-mcp.exe, README.md, THIRD_PARTY_NOTICES.md, extensions/), 코드 페이지 949 → 실행 후 949 로 복구 확인
- **미검증**: `scripts\dist.bat arm64`(ARM64 빌드 도구 필요), `scripts/dist.sh`(문법 검사 `bash -n` 만 통과, Linux 실기 미실행)

### 인수인계 사항
- **다음 작업 순서**: 사용자에게 🔴 결정(D-01, D-05, D-06, D-12, D-13) 확인 → Phase 1.1 GUI 프로토타입(한글 IME·메모리 실측).
- GUI 연결 시 `mdx-app` 릴리스 빌드에 `windows_subsystem = "windows"` 지정 필요.
  `--info` 같은 콘솔 출력 명령은 부모 콘솔에 붙는(AttachConsole) 방식으로 유지할 것.
- `dist.bat` 는 **CRLF + UTF-8** 이어야 한다. 1~5행(코드 페이지 변경 전)에는 ASCII 만 사용. `chcp 65001` 후 끝에서 원래 코드 페이지로 복구.
- `dist.sh` 를 커밋할 때 실행 권한 부여: `git add --chmod=+x scripts/dist.sh` (Windows 는 filemode=false)
- 내장 테마는 `include_str!("../../../assets/themes/*.toml")` 로 바이너리에 포함됨 — 경로 이동 시 함께 수정.
- 예제 확장 매니페스트는 mdx-ext-api / mdx-ext-host 테스트가 읽으므로 형식 변경 시 함께 수정.
- 언어 탐지에서 `.m` 은 Objective-C 로 처리(MATLAB 과 충돌), `.mdx` 는 연결하지 않음(D-15).
- 캐릭터셋 탐지의 `region_hint` 는 아직 CLI 에서 None — Phase 2.6 에서 OS 로캘 연동.
- `git status` 의 이름 변경 항목: `path` = 원래 경로, `rename` = 새 경로 (VS Code 와 동일한 필드 의미, `-z` 출력은 새 경로가 먼저 나옴).
