#!/bin/sh
# Orko sunucu düğümünü kurar ya da günceller. Sunucuda, sudo ile çalıştırılır:
#   sudo sh kur.sh <orko programı> <tor paketi .tar.gz> [test|yerel] [başlangıç zamanı]
# Program ve Tor paketi bu betikle aynı klasöre önceden kopyalanır. Tor paketi Tor Browser
# geliştiricilerinin imzasıyla doğrulanmış resmi "expert bundle"dır (bkz. Orko-Sunucu-Plani.md).
# Veri (/var/lib/orko-dugum) ve onion anahtarı güncellemede korunur.
set -eu
PROGRAM="$1"; TORPAKET="$2"; AG="${3:-test}"; BASLANGIC="${4:-}"
[ "$(id -u)" = 0 ] || { echo "sudo ile çalıştırın"; exit 1; }
id orkodugum >/dev/null 2>&1 || useradd --system --home-dir /var/lib/orko-dugum --shell /usr/sbin/nologin orkodugum
install -d -o root -g root -m 755 /opt/orko-dugum /etc/orko-dugum
install -d -o orkodugum -g orkodugum -m 700 /var/lib/orko-dugum
systemctl stop orko-dugum 2>/dev/null || true
install -o root -g root -m 755 "$PROGRAM" /opt/orko-dugum/orko
install -o root -g root -m 755 "$(dirname "$0")/baslat.sh" /opt/orko-dugum/baslat.sh
rm -rf /opt/orko-dugum/tor && tar -xzf "$TORPAKET" -C /opt/orko-dugum tor && chown -R root:root /opt/orko-dugum/tor && chmod -R u=rwX,go=rX /opt/orko-dugum/tor
if [ ! -f /etc/orko-dugum/orko.env ]; then
  { echo "ORKO_AG=$AG"; [ -n "$BASLANGIC" ] && echo "ORKO_BASLANGIC=$BASLANGIC"; echo 'ORKO_ESLER=""'; } > /etc/orko-dugum/orko.env
fi
install -o root -g root -m 644 "$(dirname "$0")/orko-dugum.service" /etc/systemd/system/orko-dugum.service
systemctl daemon-reload
systemctl enable --now orko-dugum
sleep 3
systemctl --no-pager --lines=5 status orko-dugum || true
echo "Kuruldu. Durum: sudo journalctl -u orko-dugum -f   ·   Sağlık: sudo cat /var/lib/orko-dugum/$AG/saglik.json"
