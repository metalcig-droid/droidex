date '+%m-%d %T.000'
date +%s
# 지난번 이후 새로 오거나 지워진 알림이 없으면 여기서 끝낸다.
[ "$since" ] && ! logcat -b events -d -T "$since" -s notification_enqueue notification_cancel notification_cancel_all | grep -q notification_ && exit
echo list
# 전체는 1MB가 넘으므로 필요한 줄만 보낸다. 내용이 여러 줄이면 다음 항목이 나올 때까지 이어진다.
dumpsys notification --noredact | awk '
    /^  Notification List:/ { list = 1; next }
    /^  [A-Za-z].*:$/ { list = 0 }
    !list { next }
    /^    NotificationRecord\(/ { keep = 0; print; next }
    /^ +[A-Za-z_.]+=/ { keep = /^ +(flags|groupKey|publicNotification|when|android\.title|android\.text|android\.bigText|mIntercept|mCreationTimeMs)=/ }
    keep'
