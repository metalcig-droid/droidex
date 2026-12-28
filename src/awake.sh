# 폰에서 실행된다. 폰이 잠들면 PC의 창도 검게 꺼지므로, 잠금은 그대로 둔 채 폰을 깨우고 폰의 실제 화면만 끈다.
# PC의 창이 모두 닫히면 끝나고, 폰은 원래대로 잠든다.
pid=/data/local/tmp/droidex-awake.pid
grep -qs droidex-awake /proc/$(cat $pid 2>/dev/null)/cmdline && exit
echo $$ > $pid
dark=
while sleep 1; pgrep -f '[s]crcpy.Server' > /dev/null; do
    case $(dumpsys power | grep -m 1 mWakefulness=) in
        *Awake*)
            [ $dark ] || continue
            if dumpsys trust | grep -m 1 deviceLocked= | grep -q deviceLocked=1; then
                # 잠금 화면은 몇 초 만에 꺼지므로 폰 자체 화면(0번)에 Shift 키를 보내 막는다. PC 창의 입력에는 섞이지 않는다.
                input -d 0 keyevent SHIFT_LEFT
            else
                cmd display power-reset 0
                dark=
            fi
            ;;
        *)
            input keyevent WAKEUP
            if [ $dark ]; then
                # 폰을 쓰려고 전원 버튼을 누른 것이므로 화면을 켜 둔다.
                dark=
            else
                sleep 1
                cmd display power-off 0
                dark=1
            fi
            ;;
    esac
done
