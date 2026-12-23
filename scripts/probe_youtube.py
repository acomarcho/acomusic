import json,re,sys,subprocess,concurrent.futures as cf,urllib.request as R,urllib.error,time
UA='Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15'
def post(u,b,h={}):
    r=R.Request(u,json.dumps(b).encode(),{'content-type':'application/json','user-agent':UA,**h}); return json.load(R.urlopen(r,timeout=20))
W={"client":{"clientName":"WEB_REMIX","clientVersion":"1.20261216.01.00","hl":"en","gl":"US"}}
VO={"clientName":"VISIONOS","clientVersion":"1.02","deviceMake":"Apple","deviceModel":"RealityDevice17,1","userAgent":UA,"osName":"visionOS","osVersion":"26.5.23O471","hl":"en","gl":"US"}
def first(q):
    s=json.dumps(post('https://music.youtube.com/youtubei/v1/search?prettyPrint=false',{"context":W,"query":q,"params":"EgWKAQIIAWoKEAkQBRAKEAMQBA=="}))
    return re.findall(r'"videoId": "([\w-]{11})"',s)[0]
def rng(u,a,b,ua=UA):
    try:
        r=R.urlopen(R.Request(u,headers={'range':f'bytes={a}-{b}','user-agent':ua}),timeout=20); return r.status,len(r.read())
    except urllib.error.HTTPError as e: return e.code,0
def one(q,vd):
    v=first(q); c=dict(VO)
    if vd: c['visitorData']=vd
    d=post('https://www.youtube.com/youtubei/v1/player?prettyPrint=false',{"context":{"client":c},"videoId":v,"contentCheckOk":True,"racyCheckOk":True},{'x-goog-visitor-id':vd} if vd else {})
    p=d['playabilityStatus']; s=d.get('streamingData',{}); a=[f for f in s.get('adaptiveFormats',[]) if f['itag']==140]
    caps=[(t['languageCode'],t.get('kind')) for t in d.get('captions',{}).get('playerCaptionsTracklistRenderer',{}).get('captionTracks',[])]
    if not a or 'url' not in a[0]: return q,v,p.get('status'),p.get('reason'),'hls' if 'hlsManifestUrl' in s else ''
    u,n=a[0]['url'],int(a[0]['contentLength']); 
    return q,v,p['status'],n,'tail',rng(u,n-50000,n-1),'mid,otherUA',rng(u,n//2,n//2+9999,'curl/8'),'hls' if 'hlsManifestUrl' in s else '',caps[:5]
qs=["nujabes feather","taylor swift cruel summer","yoasobi idol","bad bunny dtmf","queen bohemian rhapsody","billie eilish birds of a feather","radiohead creep","newjeans ditto"]
vd=post('https://music.youtube.com/youtubei/v1/visitor_id?prettyPrint=false',{"context":W})['responseContext']['visitorData']
for tag,v in(('with visitor',vd),('no visitor','')):
    print('==',tag)
    with cf.ThreadPoolExecutor(8) as ex:
        for f in [ex.submit(one,q,v) for q in qs]:
            try: print(f.result())
            except Exception as e: print('ERR',repr(e)[:200])
