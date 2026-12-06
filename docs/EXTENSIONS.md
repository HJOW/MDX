# MDX 확장 기능 개발 가이드

MDX 는 **선언형 확장 (`extension.toml`)** 과 **WebAssembly 코드 확장 (`wasmi`)** 을 모두 지원합니다.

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
api_version = 1                # 현재 지원 API 버전: 1
description = "설명"
authors = ["Author"]
# main = "plugin.wasm"         # WASM 코드 확장인 경우에만 지정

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

[[contributes.keybindings]]
command = "vendor.my-extension.run"
key = "Ctrl+Alt+M"
```

- 예제 선언형 확장: [extensions/example-hello/extension.toml](../extensions/example-hello/extension.toml)
- 예제 WASM 확장: [extensions/example-wasm-wordcount/](../extensions/example-wasm-wordcount/extension.toml)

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
