//! # mdx-core
//!
//! MDX 에디터의 GUI 비의존 핵심 로직 모음.
//!
//! - [`buffer`]    : 텍스트 버퍼 추상화 (일반 파일 / 대용량 파일 공통 인터페이스)
//! - [`column`]    : 수직(세로열) 선택의 표시 열 계산과 블록 동시 편집
//! - [`encoding`]  : 캐릭터셋 탐지, 디코딩/인코딩 (다른 캐릭터셋으로 다시 열기/저장)
//! - [`lines`]     : 줄바꿈 종류 탐지, 스트리밍 줄 수 계산
//! - [`language`]  : 파일 확장자/파일명 기반 프로그래밍 언어 탐지
//! - [`file_info`] : 상태 표시줄용 파일 정보 (용량, 줄 수, 캐릭터셋)
//! - [`command`]   : 모든 기능의 단일 진입점인 커맨드 레지스트리 (GUI 메뉴, 단축키, MCP, 확장 공용)
//! - [`theme`]     : 밝은/어두운 테마 데이터 모델
//! - [`memory`]    : 메모리 예산(512MB) 상수 및 캐시 예산 관리
//!
//! 이 크레이트는 GUI 프레임워크에 의존하지 않는다. (HISTORY.md D-01 결정과 무관하게 유지)

pub mod buffer;
pub mod column;
pub mod command;
pub mod config;
pub mod encoding;
pub mod file_info;
pub mod i18n;
pub mod ipc;
pub mod language;
pub mod large_file;
pub mod lines;
pub mod memory;
pub mod search;
pub mod text_ops;
pub mod theme;

/// 제품 이름 (창 제목, 정보 대화상자 등에 사용)
pub const APP_NAME: &str = "MDX";

/// 제품 버전 (워크스페이스 Cargo.toml 의 version 값)
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
