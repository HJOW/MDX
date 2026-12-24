# MDX 확장 기능 개발 가이드

MDX 는 세 가지 확장 방식을 지원합니다.

| 방식 | 할 수 있는 일 | 실행 권한 |
|---|---|---|
| 선언형 (`extension.toml`) | 언어, 문법, 테마, 단축키 | 코드 없음 |
| WASM 코드 (`main`) | 커맨드, 문서 읽기·편집 | 샌드박스 (파일·네트워크 접근 불가, 메모리·시간 제한) |
| 네이티브 플러그인 (`native`) | 위 기능 + 우측 사이드바, 설정 탭, 스레드, 파일·네트워크 | **MDX 와 같은 권한** (샌드박스 없음) |

필요한 기능이 WASM 으로 충분하면 WASM 을 쓰는 편이 안전합니다.

---

## 1. 확장 폴더 위치

| 구분 | 경로 |
|---|---|
| 기본 제공 확장 | `<실행 파일 폴더>/extensions/<확장폴더>/extension.toml` |
| 사용자 설치 확장 (일반) | Windows `%APPDATA%\MDX\extensions\`, Linux `~/.config/mdx/extensions/` |
| 사용자 설치 확장 (휴대용 모드) | `<실행 파일 폴더>/mdx-data/extensions/` |

---

## 2. 매니페스트 형식 (`extension.toml`)

```toml
id = "vendor.my-extension"     # 소문자/숫자/하이픈/점만 허용
name = "내 확장 기능"
version = "0.1.0"
api_version = 1                # 현재 지원 API 버전: 2 (네이티브 플러그인은 2 필요)
description = "설명"
authors = ["Author"]
# main = "plugin.wasm"         # WASM 코드 확장인 경우에만 지정
# native = "my_plugin"         # 네이티브 플러그인인 경우에만 지정 (main 과 함께 쓸 수 없음)

[[contributes.languages]]
id = "mylang"
name = "MyLang"
extensions = ["my"]
file_names = ["Myfile"]

[[contributes.syntaxes]]
language = "mylang"
path = "syntaxes/mylang.sublime-syntax"

[[contributes.themes]]
path = "themes/mytheme.toml"

[[contributes.commands]]
id = "vendor.my-extension.run" # 반드시 "<확장ID>." 으로 시작
title = "내 확장 실행"
expose_to_mcp = true
# 아래 항목은 api_version 2 부터 사용
# description = "설명 (MCP 도구 설명으로도 사용)"
# kind = "mutating"            # readOnly | mutating(기본) | destructive(MCP 호출 시 사용자 확인)
# args_schema = '{ "type": "object", "properties": {} }'   # 인자 JSON Schema

[[contributes.keybindings]]
command = "vendor.my-extension.run"
key = "Ctrl+Alt+M"

# 화면 기여는 네이티브 플러그인만 사용할 수 있습니다. ID 는 "<확장ID>." 으로 시작해야 합니다.
# [[contributes.sidebar_views]]  # 우측 사이드바
# id = "vendor.my-extension.panel"
# title = "내 화면"
#
# [[contributes.settings_tabs]]  # 설정 창 탭
# id = "vendor.my-extension.settings"
# title = "내 설정"
```

- 예제 선언형 확장: [extensions/example-hello/extension.toml](../extensions/example-hello/extension.toml)
- 예제 WASM 확장: [extensions/example-wasm-wordcount/](../extensions/example-wasm-wordcount/extension.toml)
- 예제 네이티브 테마 플러그인 (베이지·빨강 테마): 저장소의 `examples/native-themes/` (배포판 `extensions/example-themes/` 에 함께 번들됨)
- 예제 네이티브 화면·스레드 플러그인: 저장소의 `examples/native-plugin/` (배포판에는 들어 있지 않음)

---

## 3. WASM 코드 확장 호스트 ABI (`"mdx"` 네임스페이스)

WASM 모듈은 `"memory"` 선형 메모리를 내보내야 하며(`(memory (export "memory") 1)`), 진입 함수는 커맨드 접미사(예: `vendor.ext.count` → `count`), `mdx_run`, `run` 중 하나(`() -> i32` 또는 `()`)를 내보냅니다.

### 임포트 가능한 호스트 함수

| 함수 | 시그니처 | 설명 |
|---|---|---|
| `mdx_notify` | `(ptr: i32, len: i32)` | 에디터 상태 표시줄에 알림 출력 |
| `mdx_log` | `(ptr: i32, len: i32)` | 표준 오류 로그 출력 및 결과 로그 기록 |
| `mdx_get_text_len` | `() -> i32` | 활성 문서 UTF-8 바이트 길이 (없으면 `-1`) |
| `mdx_get_text` | `(out_ptr: i32, out_cap: i32) -> i32` | 활성 문서 본문 복사, 기록된 바이트 수 반환 (`out_cap` 부족 시 `-1`) |
| `mdx_replace_range` | `(start: i32, end: i32, ptr: i32, len: i32) -> i32` | 활성 문서 바이트 범위 교체 (성공 `0`, 실패 `-1`) |
| `mdx_get_command` | `(out_ptr: i32, out_cap: i32) -> i32` | 호출된 커맨드 ID 문자열 복사 |
| `mdx_get_args` | `(out_ptr: i32, out_cap: i32) -> i32` | JSON 인자 문자열 복사 |
| `mdx_set_result` | `(ptr: i32, len: i32) -> i32` | 호출자에게 돌려줄 JSON/텍스트 결과 설정 |
| `mdx_execute_command` | `(id_ptr: i32, id_len: i32, args_ptr: i32, args_len: i32) -> i32` | 에디터 내장 커맨드 실행 요청 |

### 보안 및 리소스 제한
- **메모리 제한**: 모듈별 최대 8MB 선형 메모리(`StoreLimits`), 전체 확장 합계 `BudgetKind::Extensions` (**32MB**) 제한.
- **실행 시간 제한**: 호출당 `MAX_EXT_FUEL` (5,000,000 명령) 제한 — 무한 루프 진입 시 안전하게 트랩 중단됩니다.
- **파일 접근 차단**: WASI/파일시스템/네트워크 직접 접근은 제공하지 않으며, 허용된 호스트 API 만을 통해 문서와 상호작용합니다.

---

## 4. 네이티브 플러그인 (Rust DLL / SO)

Rust 로 만든 동적 라이브러리(Windows `.dll`, Linux `.so`)를 MDX 가 실행 중에 로드합니다. 커맨드 외에 Rust 코드 기반 커스텀 테마 제공(`NativePlugin::themes`), 우측 사이드바와 설정 탭 화면을 만들 수 있고, 스레드·파일·네트워크를 자유롭게 씁니다.

### 4.1 만들기

`Cargo.toml`:

```toml
[package]
name = "my-plugin"
version = "0.1.0"
edition = "2024"

[lib]
name = "my_plugin"          # extension.toml 의 native 값과 같아야 함
crate-type = ["cdylib"]

[dependencies]
mdx-ext-api = { path = "<MDX 저장소>/crates/mdx-ext-api" }   # 또는 git = "<MDX 저장소 주소>"
serde_json = "1"
```

`src/lib.rs`:

```rust
use mdx_ext_api::sdk::{Host, InitContext, NativePlugin};
use mdx_ext_api::ui::{RenderContext, UiEvent, View, Widget};
use serde_json::{Value, json};

struct MyPlugin { clicks: u32 }

impl NativePlugin for MyPlugin {
    fn new(_init: InitContext, _host: &Host) -> Result<Self, String> {
        Ok(MyPlugin { clicks: 0 })
    }

    fn execute_command(&mut self, host: &Host, _id: &str, _args: Value) -> Result<Value, String> {
        host.notify("안녕하세요");
        Ok(json!({ "ok": true }))
    }

    fn render(&mut self, _host: &Host, _view_id: &str, _context: &RenderContext) -> View {
        View {
            body: vec![Widget::label(format!("{}번 눌렀습니다", self.clicks)), Widget::button("add", "누르기")],
            ..Default::default()
        }
    }

    fn handle_event(&mut self, _host: &Host, _view_id: &str, event: UiEvent) {
        if matches!(event, UiEvent::Click { id } if id == "add") {
            self.clicks += 1;
        }
    }
}

mdx_ext_api::export_native_plugin!(MyPlugin);
```

`extension.toml`:

```toml
id = "vendor.my-plugin"
name = "내 플러그인"
version = "0.1.0"
api_version = 2
native = "my_plugin"        # Windows: my_plugin.dll, Linux: libmy_plugin.so 를 찾음

[[contributes.commands]]
id = "vendor.my-plugin.hello"
title = "인사하기"

[[contributes.sidebar_views]]
id = "vendor.my-plugin.panel"
title = "내 플러그인"
```

### 4.2 설치

1. `cargo build --release` 로 빌드합니다. 사용할 OS 와 CPU(x86-64 / ARM64)마다 따로 빌드해야 합니다.
2. 사용자 확장 폴더(1장) 아래 새 폴더에 `extension.toml` 과 라이브러리 파일을 함께 넣습니다.
3. `보기 → 설정 → 확장 기능` 에서 「다시 불러오기」를 누르고, 목록에서 플러그인을 **체크해 실행을 승인**합니다. 네이티브 플러그인은 MDX 와 같은 권한으로 실행되므로, 폴더에 넣은 것만으로는 실행하지 않습니다.

- 우측 사이드바는 툴바 오른쪽 끝 버튼, `보기` 메뉴, `Ctrl+Alt+B` 로 엽니다. 화면을 제공하는 확장이 없으면 버튼과 메뉴가 나타나지 않습니다.
- 플러그인을 끄면 화면·커맨드는 바로 사라지지만, 라이브러리 파일은 MDX 를 종료할 때까지 사용 중입니다. 새로 빌드한 파일로 바꾸려면 MDX 를 종료한 뒤 복사하고 다시 실행하세요.

### 4.3 동작 방식

- **호출 순서**: 모든 함수는 MDX 의 UI 스레드에서 한 번에 하나씩 불립니다. 오래 걸리는 일은 `std::thread::spawn` 으로 옮기고, 끝나면 `HostHandle::request_update()` 를 부르세요. 그러면 UI 스레드에서 `tick()` 이 불리고 화면을 다시 그립니다.
- **`Host` 와 `HostHandle`**: `Host` 는 MDX 가 플러그인을 부르는 동안 그 스레드에서만 쓸 수 있습니다(다른 스레드로 옮기면 컴파일되지 않음). 작업 스레드에는 `host.handle()` 을 넘기세요.
- **에디터 커맨드 실행**: `host.request_command(번호, "커맨드 ID", 인자)` 로 예약하면 지금 호출이 끝난 뒤 실행되고 결과가 `command_result()` 로 옵니다. MDX 가 추가로 확인하지 않으므로, 문서나 파일을 바꾸는 커맨드는 플러그인이 먼저 사용자의 동의를 받아야 합니다.
- **화면**: 플러그인은 위젯 목록만 돌려주고 MDX 가 그립니다. 테마·글꼴·한글 입력이 그대로 적용되고, 플러그인에 GUI 라이브러리를 넣지 않아 파일이 작습니다. 위젯: `Label`, `Markdown`, `Button`, `TextInput`, `Select`, `Checkbox`, `Row`, `Group`, `Collapsible`, `Separator`, `Space`.
- **커스텀 테마 제공**: `NativePlugin::themes(&mut self) -> Vec<mdx_ext_api::theme::ThemeDefinition>` 을 구현하면 외부 TOML 파일 없이 Rust 코드에서 직접 정의한 테마를 본체에 등록할 수 있습니다. 등록된 테마는 `보기 → 테마`, `보기 → 설정 → 일반`, `view.setTheme`, `host.set_theme(...)` 에서 바로 선택할 수 있습니다 (`examples/native-themes/` 참고).
- **저장 위치**: `InitContext::data_dir` (`<설정 폴더>/extension-data/<확장 ID>/`) 를 쓰세요. 폴더는 필요할 때 직접 만듭니다.

| `Host` 함수 | 설명 |
|---|---|
| `notify(글)` | 상태 표시줄 알림 |
| `set_theme(이름)` | 활성 테마를 내장 테마(`"system"`, `"light"`, `"dark"`) 또는 확장 테마(ID·이름)로 즉시 전환 |
| `active_document(최대 크기)` | 활성 문서의 제목·경로·언어와, 요청한 경우 전체 글자·선택 영역 |
| `workspace_folder()` | 열린 작업 폴더 경로 |
| `replace_range(시작, 끝, 글)` | 활성 문서의 바이트 범위 교체 (실행 취소 1번으로 되돌림) |
| `commands()` | 등록된 에디터 커맨드 목록과 인자 스키마 |
| `request_command(번호, ID, 인자)` | 에디터 커맨드 실행 예약 |
| `write_clipboard(글)` | 클립보드에 쓰기 |
| `handle().request_update()` / `handle().log(글)` | 화면 갱신 요청 / 로그 (모든 스레드) |

### 4.4 호환성과 안정성

- 플러그인과 MDX 는 고정된 C ABI 와 JSON 메시지로만 통신하므로 **서로 다른 Rust 버전으로 빌드해도 됩니다**. ABI 가 바뀐 MDX 는 이전 플러그인을 로드하지 않고 다시 빌드하라고 알려 줍니다. (`mdx_ext_api::native::NATIVE_ABI_VERSION`)
- 플러그인의 패닉은 오류로 바뀌어 MDX 는 계속 동작합니다. 이를 위해 `panic = "abort"` 로 빌드하지 마세요. 잘못된 `unsafe` 코드나 무한 반복은 막을 수 없습니다.
- 로드에 실패한 플러그인은 건너뛰고 이유를 `설정 → 확장 기능` 에 표시합니다. 나머지 확장과 MDX 는 그대로 동작합니다.
- 다른 언어로 만들려면 `crates/mdx-ext-api/src/native.rs` 의 C 구조체와 함수 두 개(`mdx_plugin_abi_version`, `mdx_plugin_init`)를 구현하면 됩니다.
