const project = 'matiserv/NGineHub';
export const repo = 'https://github.com/'+project;
export const platforms = [['debian13','Debian 13'], ['fedora','Fedora'], ['arch','Arch Linux']];
export const binaries = ['NGineHub-Setup-x64.exe','NGineHub-portable-x64.zip',
  ...platforms.map(([id])=>`NGineHub-linux-${id}-x64.tar.gz`)];
export const sums = 'SHA256SUMS.txt';
const names = [...binaries,sums];
const stable = /^v(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/;
export const remotePath = tag=>`${repo}/releases/download/${tag}`;
export const mb = bytes=>(bytes/1e6).toFixed(1);

export function publishedRelease(info) {
  const tag = info.tag_name;
  if (info.draft!==false || info.prerelease!==false || !stable.test(tag) || !Array.isArray(info.assets))
    throw Error('Nieprawidłowe wydanie stabilne NGineHub.');
  const assets = names.map(name=>{
    const found = info.assets.filter(a=>a.name===name);
    const file = found[0];
    if (found.length!==1 || file.state!=='uploaded' || file.browser_download_url!==remotePath(tag)+'/'+name ||
        !Number.isSafeInteger(file.size) || file.size<=0 || !/^sha256:[a-f0-9]{64}$/.test(file.digest))
      throw Error(`Niepełne wydanie ${tag}. Sprawdź ${name}.`);
    const {size,state,digest,browser_download_url} = file;
    return {name,size,state,digest,browser_download_url};
  });
  return {tag_name:tag,draft:false,prerelease:false,assets};
}

export async function latestRelease() {
  const res = await fetch(`https://api.github.com/repos/${project}/releases/latest`,{
    headers:{Accept:'application/vnd.github+json',...typeof window==='undefined' ? {'User-Agent':'NGineHub-WEB'} : {}},
    signal:AbortSignal.timeout(10000), redirect:'error', referrerPolicy:'no-referrer', credentials:'omit'
  });
  if (!res.ok) throw Error('GitHub API HTTP '+res.status);
  return publishedRelease(await res.json());
}

export function newestTags(tags) {
  return [...new Set(tags)].filter(tag=>stable.test(tag)).sort((a,b)=>{
    const x = a.slice(1).split('.').map(Number), y = b.slice(1).split('.').map(Number);
    return y[0]-x[0] || y[1]-x[1] || y[2]-x[2];
  });
}


export async function refreshDownloads(section) {
  const {tag_name:tag,assets} = await latestRelease();
  const current = section.dataset.release;
  if (tag===current || newestTags([tag,current])[0]!==tag) return;
  const links = Array.from(section.querySelectorAll('a[download]'));
  if (links.length!==binaries.length) return;
  const version = tag.slice(1);
  section.querySelector('[data-version]').textContent = tag;
  for (const [i,link] of links.entries()) {
    const file = assets[i];
    link.href = file.browser_download_url;
    const label = link.querySelector('span');
    const size = mb(file.size);
    label.textContent = label.textContent.split(' · ')[0]+' · '+
      (document.documentElement.lang==='en' ? size : size.replace('.',','))+' MB';
  }
  section.querySelector('[data-sums]').href = remotePath(tag)+'/'+sums;
  const note = section.querySelector('[data-difference]');
  note.hidden = section.dataset.source===version;
  note.querySelector('span').textContent = note.dataset.difference.replace('{package}',version);
  section.dataset.release = tag;
  const metadata = document.querySelector('script[type="application/ld+json"]');
  const graph = JSON.parse(metadata.textContent);
  const app = graph['@graph'].find(item=>item['@type']==='SoftwareApplication');
  app.softwareVersion = version;
  app.downloadUrl = links[0].href;
  metadata.textContent = JSON.stringify(graph).replaceAll('<','\\u003c');
}
