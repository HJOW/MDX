# MDX

MDX 는
개발자가 서브 용도로 활용하기 위한 텍스트 편집기이자
Markdown (.md) 파일 뷰어 (인쇄 지원) 및 편집기 역할을 모두 수행할 수 있습니다.

- 세부 계획: [PLAN.md](PLAN.md)
- 작업 기록: [HISTORY.md](HISTORY.md)
- 사용자 설명서: [docs/USER_GUIDE.md](docs/USER_GUIDE.md)
- 로컬 MCP 안내: [docs/MCP_SETUP.md](docs/MCP_SETUP.md)
- 확장 개발 가이드: [docs/EXTENSIONS.md](docs/EXTENSIONS.md)

## 주요 기능

- **초경량 런처 & 동적 라이브러리 분리**: 실행 파일(`mdx` / `mdx.exe`)을 경량 런처로 분리해 용량을 대폭 줄이고, 실행 시 간단한 네이티브 스플래시 화면을 즉시 표시한 뒤 동일 경로의 주 구현 동적 라이브러리(`mdx_app.dll` / `libmdx_app.so`)를 로드
- **가상화 텍스트 편집기 & 대용량 파일 지원**: PieceTable + 256KB 블록 LRU 캐시(32MB 초과 파일), 8KB 긴 줄 가로 가상화, UTF-8/UTF-16/CP949/Shift_JIS 탐지·변환, 한글 IME 조합, 공백 정리·정규식 폴더 검색, `Alt`+드래그 수직(열) 선택 및 여러 줄 동시 편집, 파일·폴더를 창에 끌어다 놓아 열기
- **문법 강조 & Markdown 문서 모드**: `syntect` 체크포인트 증분 강조 + 지연 로딩(**SQL**·TypeScript·TOML·Kotlin·Dockerfile·PowerShell·INI 등 내장 문법 포함, 검색 가능한 언어 선택 창), `pulldown-cmark` GFM 렌더링, 순수 Rust Mermaid 도표 렌더링
- **별도 설정 창, 기본 글꼴 & 기본 프로그램 등록**: 최초 실행 시 D2Coding·NanumGothicCoding·Consolas·고정폭 글꼴을 순서대로 자동 선택하고, 이후 사용자 설정은 보존하며 독립 OS 설정 창에서 즉시 변경 가능. Markdown 과 문법 강조 언어의 확장자를 Windows·Linux 기본 프로그램으로 등록/해제
- **선택형 메모 복원**: 명시적으로 켠 경우 종료 시 내용이 있는 미저장 새 문서를 설정 폴더의 복원 영역에 보존하고 다음 실행에서 탭 순서·커서와 함께 복원
- **내장 라이선스 고지**: `도움말 → 라이선스 및 써드파티 고지…` 메뉴에서 MDX Apache-2.0 전문과 실행 파일에 포함된 써드파티 고지를 확인·복사
- **A4 인쇄 & PDF 내보내기**: 공용 페이지 분할, 흰 바탕 A4 인쇄 미리보기, `krilla` PDF 내보내기, Windows GDI / Linux CUPS 인쇄
- **Git 연동 (VS Code 벤치마킹)**: 상태 감시, 나란히/인라인 Diff, 여백 변경 줄, 헝크·선택 줄 스테이징, 브랜치/원격/스태시, 병합 충돌 해결, 커밋/파일 기록 및 선택 버전 비교, Blame
- **AI Agent (번들 플러그인)**: OpenCode·OpenAI API·Claude Platform·Ollama·LM Studio 를 여러 개 등록해 우측 사이드바에서 대화. 공급자·모델·추론 수준 선택, 문서 읽기·수정·폴더 검색·터미널 명령 실행, 민감한 작업의 권한 설정(수동 / 모두 허용)
- **로컬 MCP & 확장 기능**: `mdx-mcp` stdio 중계(`--headless` 지원), 선언형 확장(`extension.toml`) + `wasmi` WASM 코드 확장 샌드박스(메모리·연료 제한) + Rust 네이티브 플러그인(DLL/SO, 커스텀 테마 제공·우측 사이드바·설정 탭 화면 지원; **베이지·빨강 테마** 네이티브 플러그인 예제 번들 포함)

## 개발 및 검증

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build            # 본체 + 번들 플러그인(AI Agent, 베이지·빨강 테마 예제)
./target/debug/mdx --bench-large 1024
./target/debug/mdx --info README.md
./target/debug/mdx --git-status
```

## 배포판 생성

| 실행 환경 | 명령 | 결과물 |
|---|---|---|
| Windows x86-64 | `scripts\dist.bat x64` | `dist\mdx-<버전>-windows-x86_64.zip` |
| Windows x86-64 / ARM64 | `scripts\dist.bat arm64` | `dist\mdx-<버전>-windows-arm64.zip` |
| Linux x86-64 | `scripts/dist.sh linux-x64` | `dist/mdx-<버전>-linux-x86_64.tar.gz` |
| Linux ARM64 | `scripts/dist.sh windows-arm64` (`cargo-xwin` 필요) | `dist/mdx-<버전>-windows-arm64.zip` |

자세한 준비물은 각 스크립트 머리말 주석과 [docs/USER_GUIDE.md](docs/USER_GUIDE.md) 를 참고하세요.

## 라이센스

   Copyright 2026 MDX Contributors (HJOW)

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.

## 제 3자 라이센스 고지

[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)