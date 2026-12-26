#!/bin/sh
# Sunucu düğümünün cüzdanını servis kipinde açık tutar (sudo ile):  sudo sh cuzdan-ac.sh
# Parola /etc/orko-dugum/cuzdan-parola dosyasında durur (yalnız root okur); systemd onu
# yalnız orko-dugum servisine verir. Cüzdan açıkken adres kendiliğinden kaydolur ve gelen
# ödemeler görülür. Servis yine kazmaz. Kapatmak için: sudo sh cuzdan-ac.sh kapat
set -eu
[ "$(id -u)" = 0 ] || { echo "sudo ile çalıştırın"; exit 1; }
EK=/etc/systemd/system/orko-dugum.service.d/cuzdan.conf
PW=/etc/orko-dugum/cuzdan-parola
if [ "${1:-}" = kapat ]; then
  rm -f "$EK" "$PW"; systemctl daemon-reload; systemctl restart orko-dugum; echo "Cüzdan artık açılmıyor."; exit 0
fi
if [ ! -s "$PW" ]; then
  K=/root/orko-gelistirme-cuzdani.txt
  [ -f "$K" ] || { echo "Parola yok: $PW dosyasına parolayı yazın (chmod 600)."; exit 1; }
  ( umask 077; sed -n 's/^Parola: //p' "$K" | head -1 | tr -d '\n' > "$PW" )
  [ -s "$PW" ] || { echo "Parola $K içinde bulunamadı."; rm -f "$PW"; exit 1; }
fi
chmod 600 "$PW"; chown root:root "$PW"
install -d -m 755 "$(dirname "$EK")"
printf '[Service]\nLoadCredential=cuzdan-parola:%s\n' "$PW" > "$EK"
systemctl daemon-reload
systemctl restart orko-dugum
sleep 5
systemctl is-active orko-dugum
journalctl -u orko-dugum --no-pager -n 6 | grep -i "cüzdan" || true
