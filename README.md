# DroiDex

폰의 앱을 하나씩, 또는 갤럭시 폰의 삼성 DeX를 리눅스 PC에서 창으로 띄우는 앱입니다.
삼성전자와 관련 없는 비공식 앱입니다.

## 내려받기

- **윈도우:** [droidex-windows-x86_64.zip](https://github.com/metalcig-droid/droidex/releases/latest/download/droidex-windows-x86_64.zip)을 받아 압축을 풀고 `droidex.exe`를 실행하세요. 자세한 내용은 그 안의 `README.txt`에 있습니다.
  게시자 인증서가 없어 "Windows의 PC 보호" 창이 뜨면 **추가 정보 > 실행**을 누릅니다. 윈도우에서는 아직 충분히 시험하지 못했습니다.
- **리눅스:** [droidex-x86_64.tar.gz](https://github.com/metalcig-droid/droidex/releases/latest/download/droidex-x86_64.tar.gz)

## 필요한 것

- 안드로이드 10 이상 폰. DeX는 One UI 8 이상 갤럭시에서만 됩니다. (갤럭시로만 시험했고, 다른 회사 폰은 아직 시험하지 못했습니다)
- 64비트(x86_64) 리눅스: Ubuntu 22.04, Debian 12, Fedora 36 또는 그 이후 버전 등 (glibc 2.35 이상)
- 처음 한 번 연결할 때 쓸 USB 데이터 케이블

## 실행

```bash
tar xzf droidex-x86_64.tar.gz
./droidex/droidex
```

파일 관리자에서 압축을 풀고 `droidex`를 더블클릭해도 됩니다.

필요한 라이브러리가 없으면 설치할지 묻고 자동으로 설치합니다(apt, dnf, zypper, pacman).
이후 폰 설정은 화면의 안내를 따라 하면 됩니다. **앱 메뉴에 추가**를 누르면 앱 목록에서 실행할 수 있습니다.

## 사용

- 폰을 연결하고 앱을 연 뒤 **DeX 시작**을 누릅니다.
  화면 아래의 **앱을 열면 DeX 바로 시작**을 체크하면 다음부터는 앱을 열 때 DeX까지 바로 시작됩니다.
- **앱을 창으로 열기**를 누르면 폰의 앱 목록이 나옵니다. 앱을 누르면 독립된 PC 창으로 열리고, 창 크기를 바꾸면 앱 화면도 맞춰 바뀝니다.
  DeX와 함께 쓸 수 있고, DeX가 안 되는 폰에서는 이 화면이 바로 나옵니다. 소리는 폰마다 한 창에서만 PC로 나옵니다.
- 폰을 두 대 이상 연결하면 위쪽에 **폰 선택**이 나옵니다. 앱 창과 DeX를 폰마다 따로 열어 함께 쓸 수 있습니다.
- 소리를 PC와 폰 중 어디서 낼지 "소리 출력"에서 고릅니다. 바꾼 뒤 새로 여는 창부터 적용됩니다.
- 폰을 잠가도 열린 창은 계속 쓸 수 있습니다(안드로이드 15 이상). 잠그면 창이 2초쯤 검게 변했다가 돌아오고, 폰은 잠긴 채 화면만 꺼집니다.
  폰이 잠겨 있는 동안 DeX의 작업 표시줄은 폰이 숨깁니다. 잠금을 풀면 다시 나옵니다.
  아래쪽의 '폰 자동 잠금 막기'를 켜면 창이 떠 있는 동안 폰이 저절로 잠기지 않고 화면만 꺼집니다. 그동안 다른 사람이 폰을 바로 쓸 수 있으니 폰을 곁에 두세요.
  폰을 쓰려면 전원 버튼을 누르세요. 창이 열려 있는 동안에는 폰이 완전히 잠들지 않아 배터리를 더 씁니다.
- **무선으로 시작**을 한 번 누르면 다음부터는 케이블 없이도 연결됩니다.
  폰을 재부팅하면 이 연결은 닫힙니다.
- **재부팅한 뒤에도 케이블 없이 쓰려면** 폰의 개발자 옵션에서 **무선 디버깅**을 켜고 "이 네트워크에서 항상 허용"을 체크하세요.
  USB로 한 번 연결했던 폰이면 같은 공유기에서 자동으로 찾아 연결합니다.
  안드로이드 17에서는 재부팅해도 무선 디버깅이 다시 켜집니다. 그 이전 버전에서는 재부팅한 뒤 직접 켜야 할 수 있습니다.
- 갤럭시의 **보안 위험 자동 차단**이 켜지면 디버깅이 모두 꺼집니다. 자동 차단을 끈 뒤 같은 화면 아래쪽의 **자동으로 켜기**도 꺼야 30분 뒤 다시 켜지지 않습니다.
- 한글과 영문은 **Shift+Space**로 전환합니다.
- DeX를 켤 때 가끔 폰이 "사용할 애플리케이션"을 물으면 **One UI 홈**을 고르세요. 폰이 띄우는 창입니다.
- 최근 앱 화면이 안 닫히면 앱의 **최근 앱 화면 닫기**를 누르세요.
- **DeX 해상도**는 모니터 비율에 자동으로 맞춥니다. FHD부터 4K, 울트라와이드까지 직접 고를 수도 있습니다.
  해상도가 높을수록 작업 공간이 넓어지고 글자와 아이콘은 작아집니다. 4K 모니터의 자동값은 QHD입니다.
  해상도가 높을수록 PC와 네트워크를 많이 쓰므로, 버벅이면 낮추세요.
- 해상도에서 **전체 화면**을 고르면 모니터 해상도 그대로 화면을 꽉 채웁니다. **왼쪽 Alt+F**로 켜고 끕니다.
- **창 정렬** 버튼으로 DeX에 열린 창을 2~5개로 나눠 배치합니다. 최근에 쓴 창부터 왼쪽 위 칸에 놓입니다.
- 공용 Wi-Fi를 쓰기 전에는 폰의 USB 디버깅을 끄는 것이 안전합니다.

## 문제가 생기면

`./droidex --check`를 실행하면 없는 라이브러리와 폰 상태를 보여줍니다.
실행 기록은 DeX가 `~/.local/share/droidex/dex/`, 앱 창이 `~/.local/share/droidex/apps/`에 있습니다.

## 제거

```bash
rm -rf ~/.local/bin/droidex ~/.local/share/droidex ~/.config/droidex \
  ~/.local/share/applications/droidex.desktop ~/.local/share/icons/hicolor/scalable/apps/droidex.svg
sudo rm -f /etc/udev/rules.d/70-droidex.rules
```

## 직접 빌드

`./build.sh` (podman 필요)를 실행하면 리눅스용 `dist/droidex-x86_64.tar.gz`와 윈도우용 `dist/droidex-windows-x86_64.zip`이 만들어집니다.

## 포함된 소프트웨어

[scrcpy](https://github.com/Genymobile/scrcpy)와 adb(Apache-2.0), [FFmpeg](https://ffmpeg.org)(LGPL-2.1+), [SDL](https://libsdl.org)(zlib), [libusb](https://libusb.info)(LGPL-2.1+), [Pretendard](https://github.com/orioncactus/pretendard)(OFL-1.1).
scrcpy 공식 배포본의 파일을 수정 없이 사용합니다. 그 밖에 쓰는 Rust 라이브러리는 `Cargo.lock`에 있습니다.
