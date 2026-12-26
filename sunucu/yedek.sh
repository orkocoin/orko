#!/bin/sh
# Bir sunucunun onion anahtarını parolayla şifreleyip bilgisayara yedekler.
#   sh yedek.sh oracle        -> orko-onion-oracle-<tarih>.tar.gz.gpg
# Anahtar kaybolursa sunucunun .onion adresi değişir ve programa yazılı buluşma adresi çalışmaz.
# Geri yükleme: gpg -d dosya | sudo tar -xz -C /var/lib/orko-dugum/<ağ>/tor  (sonra chown -R orkodugum:orkodugum)
set -eu
S="$1"; AG="${ORKO_AG:-test}"; F="orko-onion-$S-$(date +%Y%m%d).tar.gz.gpg"
ssh "$S" "sudo tar -czf - -C /var/lib/orko-dugum/$AG/tor onion" | gpg --symmetric --cipher-algo AES256 -o "$F"
echo "Yedek: $F  (parolayı ayrı bir yerde saklayın)"
