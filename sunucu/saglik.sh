#!/bin/sh
# Sunucuların sağlığını bilgisayardan kontrol eder (SSH ile saglik.json okunur).
#   sh saglik.sh oracle oracle2      (SSH takma adları)
# Sorun varsa satır "SORUN" ile başlar ve betik 1 ile çıkar.
AG="${ORKO_AG:-test}"; sorun=0
for s in "$@"; do
  j=$(ssh -o ConnectTimeout=15 "$s" "sudo cat /var/lib/orko-dugum/$AG/saglik.json" 2>/dev/null) || { echo "SORUN $s: ulaşılamıyor"; sorun=1; continue; }
  simdi=$(date +%s)
  echo "$j" | python3 -c '
import json,sys
s,simdi=sys.argv[1],int(sys.argv[2]); d=json.load(sys.stdin); k=[]
if simdi-d["zaman"]>300: k.append("durum dosyası %d sn eski (program durmuş olabilir)"%(simdi-d["zaman"]))
if d["tor_hatasi"]: k.append("Tor: "+d["tor_hatasi"])
if d["disk_hatasi"]: k.append("disk: "+d["disk_hatasi"])
if d["giden"]+d["gelen"]==0: k.append("hiç eş yok")
if d["catal"]: k.append("çatal alarmı")
if d["yavas"]: k.append("bloklar çok yavaş")
print(("SORUN " if k else "tamam ")+s+": blok %d (%d sn önce), eş %d/%d"%(d["yukseklik"],d["son_blok_yasi"],d["giden"],d["gelen"])+("" if not k else " · "+"; ".join(k)))
sys.exit(1 if k else 0)' "$s" "$simdi" || sorun=1
done
exit $sorun
