# SUMZERO

**한국어** | [English](README.en.md)

VST3 플러그인으로 구현한 아날로그 스타일 콘솔 서밍(console summing)입니다. 모든 트랙에 **Channel** 모드로 하나씩 걸고, 믹스 버스에 **Bus** 모드로 하나를 겁니다. 채널 인코더와 버스 디코더는 수학적으로 정확히 역함수 쌍을 이루므로 단일 트랙만 통과할 때는 변화가 상쇄되며, 여러 트랙이 버스에서 만날 때만 캐릭터가 생겨납니다. 트랙 수가 많을수록 상호작용이 커집니다.

<p align="center">
  <img src="docs/sumzero-channel-ui.png" width="384" alt="Channel 모드의 SUMZERO: VU 미터, Fader, Summing 및 연동된 채널 수">
  <img src="docs/sumzero-bus-ui.png" width="384" alt="Bus 모드의 SUMZERO: VU 미터, 6개 콘솔 모델, Drive, Summing, Channels, Output, Bleed 및 Load">
</p>

*두 스크린샷 모두 샘플 설정과 레벨을 적용해 플러그인 자체 UI 코드로 렌더링한 이미지입니다.*

## 다운로드

**[최신 릴리스 다운로드](https://github.com/EEF-SOWA/sumzero/releases/latest)**

| 파일 | 내용물 |
| --- | --- |
| **macOS ZIP** (`SUMZERO-macOS.zip`, Apple Silicon) | `VST3` / `Standalone` + `INSTALL.txt` |
| **Windows x64 ZIP** (`SUMZERO-Windows-x64.zip`) | `VST3` / `Standalone` + `INSTALL.txt` |

CLAP과 AU는 제공하지 않습니다. DAW를 종료하고 파일을 아래 폴더에 복사한 뒤 플러그인을 다시 스캔하세요.

**macOS**

- VST3: `~/Library/Audio/Plug-Ins/VST3/`
- Standalone (`.app`): `/Applications/`

모든 사용자용으로 설치하려면 `~/Library` 대신 `/Library`를 사용합니다.

**Windows**

- VST3: `C:\Program Files\Common Files\VST3\`
- Standalone (`.exe`): 원하는 폴더에서 실행

macOS 빌드는 ad-hoc 서명만 되어 있고 공증(notarization)은 받지 않아 처음 실행할 때 차단될 수 있습니다. 해결 방법은 ZIP 안의 `INSTALL.txt`에 있습니다.

## 특징

- **버스용 6가지 콘솔 모델**: Neutral, Neve, SSL, API, Harrison, Dangerous.
- **인스턴스 간 연동**: 같은 호스트 프로세스 내 모든 인스턴스가 Summing 값을 공유하며, 버스가 활성 채널 수를 자동으로 집계합니다.
- **인스턴스별 고유 개체(Unit)**: EQ, 게인, 배음, 노이즈에 미세한 개체 편차(tolerance)를 부여합니다.
- **0샘플 레이턴시**, 32채널 버스 기준 단일 코어 CPU 점유율 약 4.5 %.
- VST3를 호스팅하고 연동하는 **Max for Live 디바이스**를 제공합니다.

모든 컨트롤의 상세 설명과 실측 한계치는 [MANUAL.md](MANUAL.md)에서 확인할 수 있습니다.

## 빠른 시작

1. 모든 트랙의 DAW 페이더 앞단에 SUMZERO를 걸고 기본값인 **Channel** 모드로 둡니다.
2. 믹스 버스에 SUMZERO를 걸고 **Bus** 모드로 전환합니다.
3. DAW 페이더는 0 dB로 고정하고 플러그인의 **Fader**로 믹싱합니다. 피크가 0 VU(−18 dBFS) 부근에 오도록 맞추세요.
4. 버스에서 콘솔 모델을 고른 뒤 **Drive**와 **Summing**을 조절합니다.

## 컨트롤

| 컨트롤 | 모드 | 기능 |
|---|---|---|
| Fader | Channel | 인코더 앞단 레벨 조절, −60 ~ +12 dB |
| Summing | Both | 트랙 간 상호작용 강도. 연동된 모든 인스턴스가 공유 |
| Model | Bus | 버스가 모방할 콘솔 모델 선택 |
| Drive | Bus | 출력단 구동 강도. **Zero**, **Light**, **Heavy**를 기준점으로 제공 |
| Channels | Bus | 콘솔이 반응하는 트랙 수(대역폭, 드라이브, 노이즈에 영향). **Auto CH**는 활성 인스턴스 수를 자동 반영 |
| Output | Bus | 디코더 후단 메이크업 게인, −12 ~ +12 dB |
| Bleed, Load | Bus | 사이드체인으로 구동되는 크로스토크 소스 및 전원부 새그(sag). 라우팅이 없으면 동작하지 않음 |
| Unit | Both | 현재 인스턴스의 개체 편차. **CAL**은 캘리브레이션된 기준 개체, **RND**는 무작위 개체 선택 |
| Clean | Both | 인코드/디코드 쌍만 실행. 바이패스되는 컨트롤은 패널에서 흐리게 표시 |

노브를 드래그해 조절하며, Shift 키로 미세 조절, 더블클릭으로 수치 직접 입력, Cmd/Ctrl+클릭으로 초기화를 할 수 있습니다.

### 콘솔 모델

| 모델 | THD, 1 kHz @ −2 dBFS, Drive 30 % | THD, 100 Hz @ −2 dBFS, Drive 100 % | 특성 |
|---|---|---|---|
| Neutral | −51.5 dB | −17.8 dB | SUMZERO 오리지널 보이싱 |
| Neve | −63.9 dB | −34.2 dB, even | 트랜스포머 코어, 저역부터 반응, 약간의 노이즈 증가 |
| SSL | −90.2 dB | −25.9 dB, odd | 밀어붙이기 전까지 매우 깨끗하며 한계점에서 강하게 브레이크업 |
| API | −74.2 dB | −25.2 dB, odd | 가파른 저역 코너, L/R 간 저역 블리드(bleed) 발생 |
| Harrison | −78.6 dB | −33.7 dB, even | 완만한 코어 특성, 낮은 크로스토크 |
| Dangerous | −84.4 dB | −38.2 dB, even | 코어 색채가 거의 없으며 50 kHz까지 평탄 |

각 모델은 실제 회로나 하드웨어 녹음이 아닌 공개 스펙(published specifications)을 바탕으로 설계했습니다. 참고 자료와 설계 결정은 [docs/2026-11-18-console-model-targets.md](docs/2026-11-18-console-model-targets.md)에 정리되어 있습니다.

## 지원 포맷

| 포맷 | 상태 |
|---|---|
| VST3 | macOS 및 Windows, CI 빌드 |
| Standalone | macOS 및 Windows, CI 빌드 |
| Max for Live | `max/ConsoleSum.amxd`, VST3 사전 설치 필요 |
| AU, CLAP | 미제공 |

빌드된 파일은 [다운로드](#다운로드)에서 받을 수 있습니다. 공증된 빌드와 인스톨러는 아직 없습니다. `ConsoleSum.amxd`는 ZIP에 없으므로 이 저장소에서 받으세요.

## 빌드 및 설치

안정(stable) Rust 툴체인이 필요합니다.

```sh
cargo run --release -p xtask -- bundle console_sum --release   # target/bundled/SUMZERO.{vst3,app}
cp -R target/bundled/SUMZERO.vst3 ~/Library/Audio/Plug-Ins/VST3/   # macOS, 현재 사용자
cargo run --release --bin console_sum                          # 스탠드얼론 (DAW 불필요)
```

### Max for Live

먼저 `SUMZERO.vst3`를 설치한 뒤 `max/ConsoleSum.amxd` 파일을 `User Library/Presets/Audio Effects/Max Audio Effect/`에 복사합니다. 이 디바이스는 Mode, Model, Summing, Drive, Fader, Output, Channels, Unit, Clean 파라미터를 노출하며 **EDIT** 버튼으로 전체 플러그인 창을 엽니다. Bleed와 Load는 사이드체인이 필요해 제외되었습니다. `python3 tools/make_amxd.py`로 디바이스를 다시 빌드할 수 있습니다.

## 테스트

```sh
cargo test                     # DSP, 인스턴스 연동 및 UI 레이아웃
cargo clippy --all-targets
python3 tools/render_ui.py     # 두 스크린샷 재생성 (창 및 GPU 불필요)
```

DSP 테스트는 단일 트랙 널(null), 상호변조(intermodulation) 증가, 에일리어싱, 블록 크기, 샘플레이트, 비유한(non-finite) 입력 및 골든 렌더를 검증합니다. 레이아웃 테스트는 모든 모델에 대해 두 모드를 렌더링해 텍스트 잘림, 겹침 또는 영역 초과가 발생하면 실패 처리합니다.

Linux에서 빌드하려면 X11, XCB, OpenGL, ALSA, JACK 개발 패키지가 필요합니다.

기본 실행에서 무시되는(ignored) 계측 테이블 테스트:

```sh
cargo test --release --lib -- --ignored bench_table --nocapture   # 게인, H2, H3, DC, 에일리어싱
cargo test --release --lib -- --ignored alias_table --nocapture   # 모델 및 Drive별 폴드(folded) 에너지
```

## 검증 현황

| 게이트 | 상태 |
|---|---|
| `cargo test` | Passes: 73 tests, 7 ignored (macOS arm64 & Linux x86_64, 2026-12-27) |
| `cargo clippy --all-targets` | No lints in this code (`nih_plug`의 VST3 export 매크로에서 future-compatibility 경고 발생) |
| `pluginval --strictness-level 10`, VST3 | Passes (macOS arm64, 2026-12-27) |
| DAW에서의 현재 UI 동작 | Not checked (미확인) |
| 현재 UI가 적용된 Max for Live 디바이스 | Not checked (미확인) |

타 플러그인과의 비교 계측 결과는 [docs/validation/2026-11-11-bx-reference/](docs/validation/2026-11-11-bx-reference/README.md)에 있습니다.

## 소스 구조

| 경로 | 구성 내용 |
|---|---|
| `src/dsp.rs` | 인코드/디코드 쌍, 출력단, 크로스토크, 로딩(loading), 콘솔 모델 |
| `src/hysteresis.rs` | Jiles-Atherton 트랜스포머 코어 |
| `src/lib.rs` | 파라미터, 오디오 I/O 및 프로세싱 |
| `src/link.rs` | 인스턴스 간 Summing 값 및 채널 수 공유 |
| `src/editor/` | 프런트 패널(egui) 및 헤드리스 렌더러 |
| `max/` | Max for Live 디바이스 |
| `tools/` | 계측, 청음 테스트 및 렌더링 스크립트 |

## 라이선스

이 소스 코드는 ISC 라이선스를 따릅니다([LICENSE](LICENSE) 참고, `Cargo.toml`에도 명시).

`nih_plug`가 사용하는 VST3 바인딩([vst3-sys](https://github.com/RustAudio/vst3-sys))은 GPLv3 라이선스이므로, 배포되는 VST3 빌드는 GPLv3를 준수해야 합니다.

포함된 폰트(Barlow Condensed, Inter, JetBrains Mono)는 SIL Open Font License 1.1을 따르며, 라이선스 전문은 `assets/fonts/`에 있습니다.

본문에 언급된 제품명과 회사명은 각 소유권자의 자산이며, 각 모델 설계에 참고한 공개 스펙의 콘솔을 식별하기 위한 용도로만 사용되었습니다. EON Audio는 해당 기업들과 제휴하거나 보증받지 않았습니다.
