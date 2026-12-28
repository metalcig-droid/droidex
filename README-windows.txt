DroiDex - 폰의 앱이나 갤럭시의 삼성 DeX를 윈도우 PC에서 창으로 띄우는 앱

[필요한 것]
- 64비트 윈도우 10 또는 11
- 안드로이드 10 이상 폰. DeX는 One UI 8 이상 갤럭시에서만 됩니다.
  (다른 회사 폰은 아직 시험하지 못했습니다)
- 처음 한 번 연결할 때 쓸 USB 데이터 케이블

[실행]
1. 압축을 풀고 droidex.exe를 더블클릭합니다. 따로 설치할 것은 없습니다.
2. "Windows의 PC 보호" 창이 뜨면 [추가 정보] > [실행]을 누릅니다.
   게시자 인증서가 없는 앱이라 처음 한 번 나타날 수 있습니다.
3. 화면의 안내에 따라 폰을 설정합니다.
   폰이 인식되지 않으면 USB 드라이버를 받는 버튼이 나타납니다.
4. [시작 메뉴에 추가]를 누르면 시작 메뉴에서 실행할 수 있습니다.

[사용]
- 폰을 연결하고 [DeX 시작]을 누릅니다.
- [앱을 창으로 열기]를 누르면 앱을 하나씩 PC 창으로 열 수 있습니다.
- 폰의 개발자 옵션에서 [무선 디버깅]을 켜 두면 다음부터 같은 공유기에서 폰을 자동으로 찾습니다.
  Windows 방화벽이 adb.exe를 허용할지 물으면 [개인 네트워크]를 허용하세요.
- 30분 뒤 디버깅이 저절로 꺼지면 [보안 위험 자동 차단] 화면의 [자동으로 켜기]를 끄세요.
- 전체 화면: 왼쪽 Alt+F
- 한글/영문 전환: Shift+Space
- 최근 앱 화면이 안 닫히면 [최근 앱 화면 닫기]를 누릅니다.

[제거]
아래 폴더와 바로가기를 지웁니다. 탐색기 주소창에 붙여 넣으면 열립니다.
- %LOCALAPPDATA%\Programs\DroiDex
- %LOCALAPPDATA%\DroiDex
- %APPDATA%\DroiDex
- %APPDATA%\Microsoft\Windows\Start Menu\Programs\DroiDex.lnk

[포함된 소프트웨어]
scrcpy, adb (Apache-2.0), FFmpeg (LGPL-2.1+), SDL (zlib), libusb (LGPL-2.1+), Pretendard (OFL-1.1)
scrcpy 배포본의 파일을 수정 없이 사용합니다: https://github.com/Genymobile/scrcpy
삼성전자와 관련 없는 비공식 앱입니다.
