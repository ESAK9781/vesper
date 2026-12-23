import json,glob,sys,os
from multiprocessing import Pool
from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
"""Rebuilds web/fonts/scripts from Google's Noto fonts. Usage: script_fonts.py <work-dir>, holding
noto/<family>.ttf (github.com/google/fonts), texts/<id>.json (complete.json of every Chinese,
Japanese and Korean translation) and cat.json (the catalogue). Needs fonttools."""
S=os.path.abspath(sys.argv[1]); OUT=os.path.join(os.path.dirname(os.path.abspath(__file__)),'../web/fonts/scripts/')
names={'notoserifhebrew':'hebrew','notonaskharabic':'arabic','notosanssyriac':'syriac','notoserifdevanagari':'devanagari','notoserifbengali':'bengali','notoserifgurmukhi':'gurmukhi','notoserifgujarati':'gujarati','notoseriforiya':'oriya','notoseriftamil':'tamil','notoseriftelugu':'telugu','notoserifkannada':'kannada','notoserifmalayalam':'malayalam','notoserifsinhala':'sinhala','notoserifthai':'thai','notoseriflao':'lao','notoseriftibetan':'tibetan','notoserifmyanmar':'myanmar','notoserifethiopic':'ethiopic','notosanslimbu':'limbu','notosanstifinagh':'tifinagh','notosansolchiki':'olchiki','notoserif':'latin','notoserifsc':'chinese','notoserifjp':'japanese','notoserifkr':'korean'}
def chars(ids):
    s=set()
    for i in ids:
        s|=set(json.dumps(json.load(open(f'{S}/texts/{i}.json')),ensure_ascii=False))
    s|=set(open(f'{S}/cat.json',encoding='utf8').read())
    return {c for c in s if ord(c)>0x7e}
def run(src):
    n=names[src]; f=TTFont(f'{S}/noto/{src}.ttf')
    if 'fvar' in f:
        f=instancer.instantiateVariableFont(f,{a.axisTag:(400 if a.axisTag=='wght' else 100) for a in f['fvar'].axes})
    cm=set(f.getBestCmap())
    if n in('chinese','japanese','korean'):
        ids=[os.path.basename(p)[:-5] for p in glob.glob(f'{S}/texts/*')]
        keep={ord(c) for c in chars([i for i in ids if i.startswith({'chinese':'cmn','japanese':'jpn','korean':'kor'}[n])])}
        keep|=set(range(0x3000,0x3040))|set(range(0xff00,0xff61))
        if n=='japanese': keep|=set(range(0x3040,0x3100))
    elif n=='latin': keep={c for c in cm if c>=0x100}
    else: keep=cm
    o=subset.Options(); o.layout_features=['*'] if n not in('latin','chinese','japanese','korean') else ['mark','mkmk','ccmp','locl','kern']
    o.hinting=False; o.name_IDs=['*']; o.notdef_outline=True; o.glyph_names=False
    sb=subset.Subsetter(o); sb.populate(unicodes=keep&cm); sb.subset(f)
    f.save(OUT+n+'.ttf'); return n,os.path.getsize(OUT+n+'.ttf')//1024,len(keep&cm),len(keep-cm) if n in('chinese','japanese','korean') else 0
if __name__=='__main__':
    with Pool(4) as p:
        for r in p.imap_unordered(run,names): print(*r)
