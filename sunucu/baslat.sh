#!/bin/sh
# systemd'nin çağırdığı başlatıcı: /etc/orko-dugum/orko.env'deki ayarları seçeneklere çevirir.
#   ORKO_AG=test                 Orko ortak test ağı (15 Ocak 2027'den sonra)
#   ORKO_AG=yerel                prova ağı; ORKO_BASLANGIC=<başlangıç zamanı> şart
#   ORKO_ESLER="a.onion:9333 b.onion:9333"   bilinen diğer düğümler (isteğe bağlı)
set -eu
set -- --servis --klasor "/var/lib/orko-dugum/${ORKO_AG}"
case "${ORKO_AG}" in
  test) set -- "$@" --ag test ;;
  yerel) set -- "$@" --ag yerel --baslangic "${ORKO_BASLANGIC:?prova ağı için ORKO_BASLANGIC gerekli}" ;;
  *) echo "ORKO_AG test ya da yerel olmalı" >&2; exit 2 ;;
esac
for e in ${ORKO_ESLER:-}; do set -- "$@" --es "$e"; done
# Geliştirme cüzdanı: parola systemd'den yalnız bu servise verilir (cuzdan-ac.sh kurar).
if [ -n "${CREDENTIALS_DIRECTORY:-}" ] && [ -f "$CREDENTIALS_DIRECTORY/cuzdan-parola" ]; then
  set -- "$@" --cuzdan-parola-dosyasi "$CREDENTIALS_DIRECTORY/cuzdan-parola"
fi
exec /opt/orko-dugum/orko "$@"
