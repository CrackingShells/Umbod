. "$(cd "$(dirname "$0")" && pwd)/lib.sh" || exit 1
mk u; cd $A/u
# Shift-JIS-ish brief (invalid UTF-8), committed
printf '# Brief\n\n\x8c\x92\x8b\x86\x8e\x96\x8d\x80 long real brief in legacy encoding\n' > __threads__/alpha/INTENT.md; git commit -qam sjis
wc -c __threads__/alpha/INTENT.md
$U validate | grep -E "code|message" | sed -e 's#/private[^ ]*/u/#./#g'
$U repair alpha | sed -e 's#/private[^ ]*/u/#./#g' | sed -n 2,6p
$U repair alpha --confirm >/dev/null; echo "rc=$?"
cat __threads__/alpha/INTENT.md; wc -c __threads__/alpha/INTENT.md; git diff --stat | tail -2
