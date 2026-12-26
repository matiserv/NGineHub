const get = (selector, root = document) => root.querySelector(selector);
const all = (selector, root = document) => Array.from(root.querySelectorAll(selector));
const reduced = matchMedia('(prefers-reduced-motion: reduce)');

// Animate once, just before a section enters view. All content is visible without JS.
function entrances() {
  if (reduced.matches || !('IntersectionObserver' in window) || !Element.prototype.animate) return;
  const targets = all('.block > .eyebrow, .block > h2, .showcase, .lookup, .card, .faq > div, #pobierz .wrap, .guide img');
  const observer = new IntersectionObserver(entries=>{
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      const el = entry.target;
      observer.unobserve(el);
      if (reduced.matches || entry.boundingClientRect.top < innerHeight*.65 || el.matches(':focus-within')) continue;
      const delay = el.matches('.card') && innerWidth>760 ? all('.card').indexOf(el)*55 : 0;
      const animation = el.animate([
        {opacity:.25,transform:'translateY(16px)'}, {opacity:1,transform:'translateY(0)'}
      ],{duration:420,delay,fill:'backwards',easing:'cubic-bezier(.2,.72,.23,1)'});
      el.addEventListener('focusin',()=>animation.finish(),{once:true});
    }
  },{rootMargin:'0px 0px 36px'});
  targets.forEach(el=>observer.observe(el));
  reduced.addEventListener('change',()=>observer.disconnect(),{once:true});
}

function navigation() {
  const button = get('.toggle');
  const menu = get('#menu');
  const narrow = matchMedia('(max-width: 930px)');
  function setMenu(open) {
    button.setAttribute('aria-expanded', String(open));
    menu.hidden = narrow.matches && !open;
    button.hidden = !narrow.matches;
  }
  setMenu(false);
  narrow.addEventListener('change', () => setMenu(false));
  button.onclick = () => setMenu(menu.hidden);
  document.addEventListener('click', event => {
    if (!button.contains(event.target) && !menu.hidden) setMenu(false);
  });
  document.addEventListener('keydown', event => {
    if (event.key === 'Escape' && narrow.matches && !menu.hidden) {
      setMenu(false);
      button.focus();
    }
  });
  document.addEventListener('focusin', event => {
    if (!menu.hidden && !event.target.closest('.bar')) setMenu(false);
  });
  const links = all('a',menu);
  function current() {
    for (const link of links) {
      if (link.hash && location.hash === link.hash) link.setAttribute('aria-current','location');
      else if (!link.hash && location.pathname === link.pathname) link.setAttribute('aria-current','page');
      else link.removeAttribute('aria-current');
    }
  }
  current();
  window.addEventListener('hashchange',current);
}

function languageMenu() {
  const box = get('.language');
  const links = all('a[hreflang]',box);
  const automatic = get('[data-auto]',box);
  const storageKey = 'nginehub.language';
  const pageLang = document.documentElement.lang;
  const preferred = browserLanguage();
  const choice = code => links.find(link=>link.hreflang === code);
  const query = get('.catalogue input');
  const filter = get('.catalogue select');
  const mark = () => {
    let saved;
    try { saved = localStorage.getItem(storageKey); } catch {}
    automatic.setAttribute('aria-pressed',String(!saved && pageLang===preferred));
  };
  automatic.hidden = false;
  automatic.append(Object.assign(document.createElement('span'), {textContent:preferred.toUpperCase()}));
  function updateTargets() {
    for (const link of links) {
      const url = new URL(link.href);
      url.hash = location.hash;
      if (query) {
        const value = query.value.trim();
        if (value) url.searchParams.set('q',value);
        else url.searchParams.delete('q');
        if (filter.value) url.searchParams.set('status',filter.value);
        else url.searchParams.delete('status');
        if (value || filter.value) url.hash = '';
      }
      link.href = url.href;
    }
  }
  function select(code) {
    try {
      if (code) localStorage.setItem(storageKey,code);
      else localStorage.removeItem(storageKey);
    } catch {}
    box.open = false;
    mark();
    const target = code || preferred;
    if (target !== pageLang) {
      updateTargets();
      location.assign(choice(target).href);
    } else get('summary',box).focus();
  }
  for (const link of links) {
    link.addEventListener('click',event=>{
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      select(link.hreflang);
    });
  }
  automatic.onclick = () => select(null);
  box.addEventListener('toggle',()=>{ if (box.open) { mark(); updateTargets(); } });
  for (const type of ['click','focusin']) document.addEventListener(type,event=>{
    if (box.open && !box.contains(event.target)) box.open=false;
  });
  box.addEventListener('keydown',event=>{
    if (event.key==='Escape') {
      box.open=false;
      get('summary',box).focus();
    }
  });
}

function lighting() {
  const panel = get('.visual');
  if (!panel) return;
  const scene = get('.art', panel);
  const drawing = get('img',scene);
  if (!drawing.complete) {
    scene.classList.add('loading');
    drawing.addEventListener('load', () => scene.classList.remove('loading'), {once:true});
  }
  const picker = get('.palette', panel);
  const button = get('.wave-button', panel);
  let timeout;
  let animations = [];

  function stopWave() {
    clearTimeout(timeout);
    for (const effect of animations) effect.cancel();
    animations = [];
    panel.classList.remove('previewing');
  }

  function show() {
    stopWave();
    const radio = get(':checked',picker);
    if (radio.value === 'rgb') {
      delete panel.dataset.color;
      panel.style.removeProperty('--color');
    } else {
      panel.dataset.color = radio.value;
      panel.style.setProperty('--color',getComputedStyle(radio.parentElement).getPropertyValue('--swatch'));
    }
  }

  function wave(event) {
    stopWave();
    const area = scene.getBoundingClientRect();
    // The W key is centred at (201, 325) in the editor's 800 × 430 view.
    const manual = event?.currentTarget === scene;
    const x = manual ? event.clientX-area.left : area.width*201/800;
    const y = manual ? event.clientY-area.top : area.height*325/430;
    const radius = Math.hypot(Math.max(area.width-x,x),Math.max(area.height-y,y));
    scene.style.setProperty('--x',x+'px');
    scene.style.setProperty('--y',y+'px');
    panel.classList.add('previewing');
    const duration = reduced.matches ? 600 : 1350;
    for (const layer of all('.led-wave,.wave',scene)) {
      layer.style.width = (radius*2.6)+'px';
      if (reduced.matches) {
        if (layer.matches('.led-wave')) {
          animations.push(layer.animate([{opacity:0},{opacity:1,background:'white'},{opacity:0}],{duration}));
        }
        continue;
      }
      animations.push(layer.animate([
        {transform:'translate(-50%,-50%) scale(0)',opacity:1},
        {opacity:.94,offset:.46},
        {transform:'translate(-50%,-50%) scale(1)',opacity:0}
      ],{duration}));
    }
    timeout = setTimeout(stopWave,duration+50);
  }
  get('.desk-controls',panel).removeAttribute('inert');
  picker.onchange = show;
  button.onclick = scene.onclick = wave;
  scene.style.cursor = 'crosshair';
  document.addEventListener('keydown', event => {
    if (event.key.toLowerCase() !== 'w' || event.repeat || event.defaultPrevented ||
        event.altKey || event.metaKey || event.ctrlKey || event.isComposing ||
        document.querySelector('dialog[open]') ||
        (event.target !== document.body && !panel.contains(event.target))) return;
    const box = scene.getBoundingClientRect();
    if (box.top < innerHeight && box.bottom > 0) wave();
  });
  show();
}

// Retain the last decoded frame until the replacement PNG is ready.
function changePhoto(frame, src, alt) {
  const image = get('img',frame) || new Image();
  image.alt = alt;
  if (image.src===src) return;
  const previous = image.currentSrc;
  const fade = previous && image.complete && image.naturalWidth && image.decode && frame.animate &&
    !reduced.matches && !frame.closest('dialog:not([open])');
  get('.previous-shot',frame)?.remove();
  image.src = src;
  if (!image.parentNode) frame.append(image);
  if (!fade) return;
  const cover = document.createElement('div');
  cover.className = 'previous-shot';
  cover.setAttribute('aria-hidden','true');
  cover.style.backgroundImage = 'url("'+previous+'")';
  image.after(cover);
  image.decode().then(()=>{
    if (!cover.isConnected || reduced.matches) return;
    return cover.animate([{opacity:1},{opacity:0}],{duration:240,easing:'ease-out'}).finished;
  }).catch(()=>{}).finally(()=>cover.remove());
}

function tour() {
  const viewer = get('dialog');
  if (!viewer || !viewer.showModal) return;
  const slides = all('.features details');
  const shot = get('.shot');
  const frame = get('.viewer-frame',viewer);
  let active = 0;
  let index = 0;
  for (const [i, slide] of slides.entries()) {
    get('.fallback',slide).hidden = true;
    slide.addEventListener('toggle', () => {
      if (!slide.open) return;
      active = i;
      shot.href = get('.fallback',slide).href;
      changePhoto(shot,shot.href,slide.dataset.alt);
    });
  }
  function display(n) {
    index = (n+slides.length) % slides.length;
    const slide = slides[index];
    get('h3',viewer).textContent = get('summary',slide).textContent.trim();
    changePhoto(frame,get('.fallback',slide).href,slide.dataset.alt);
    get('p',viewer).textContent = get('p',slide).firstChild.textContent;
  }
  for (const link of [get('.tour'),shot]) {
    link.setAttribute('aria-haspopup','dialog');
    link.onclick = event => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
      event.preventDefault();
      display(link === shot ? active : 0);
      viewer.showModal();
    };
  }
  get('[data-prev]',viewer).onclick = () => display(index-1);
  get('[data-next]',viewer).onclick = () => display(index+1);
  get('[data-close]',viewer).onclick = () => viewer.close();
  viewer.onkeydown = event => {
    if (event.key === 'ArrowRight') display(index+1);
    if (event.key === 'ArrowLeft') display(index-1);
  };
  viewer.onclick = event => {
    if (event.target === viewer) viewer.close();
  };
}

function catalogue() {
  const filters = get('.catalogue .filters');
  if (!filters) return;
  filters.hidden = false;
  const field = get('input',filters);
  field.value = new URLSearchParams(location.search).get('q')?.slice(0,100) || '';
  const status = get('select',filters);
  const initial = new URLSearchParams(location.search).get('status');
  if (['0','1','2'].includes(initial)) status.value = initial;
  const results = get('.results');
  const normalize = text => text.toLowerCase().replaceAll('ł','l').replaceAll('ß','ss').replaceAll('œ','oe').normalize('NFD')
    .replace(/[\u0300-\u036f]/g,'').replace(/[^a-z0-9]/g,'');
  const list = all('.device').map(brand => ({
    brand,
    note:get('.note',brand),
    groups:all('.group',brand).map(group => ({
      group,
      items:all('li',group).map(item => ({
        item, label:normalize(brand.dataset.brand + get('h3',group).firstChild.textContent + item.textContent)
      }))
    }))
  }));
  function filter() {
    const words = field.value.split(/\s+/).map(normalize).filter(Boolean);
    const state = status.value;
    const filtering = words.length || state;
    let count = 0;
    for (const {brand,note,groups} of list) {
      let visible = false;
      for (const {group,items} of groups) {
        const match = !state || group.dataset.state === state;
        let found = false;
        for (const {item,label} of items) {
          item.hidden = !match || !words.every(w => label.includes(w));
          if (!item.hidden) found = true;
        }
        group.hidden = !found;
        if (found) visible = true;
      }
      if (note) {
        const label = normalize(brand.dataset.brand + note.textContent);
        note.hidden = Boolean(state) || !words.every(w=>label.includes(w));
        if (!note.hidden) visible = true;
      }
      brand.hidden = !visible;
      brand.open = visible && Boolean(filtering);
      if (visible) count++;
    }
    results.textContent = !count ? results.dataset.empty :
      results.dataset.count.replace('{n}',count).replace('{total}',list.length);
  }
  function revealBrand() {
    filter();
    const brand = document.getElementById(location.hash.slice(1));
    if (brand?.classList.contains('device')) {
      field.value = status.value = '';
      filter();
      brand.open = true;
      brand.scrollIntoView({behavior:'instant'});
    }
  }
  field.oninput = status.onchange = filter;
  get('button',filters).onclick = () => {
    field.value = status.value = '';
    filter();
    field.focus();
  };
  window.addEventListener('hashchange',revealBrand);
  revealBrand();
}

navigation();
languageMenu();
lighting();
tour();
catalogue();
entrances();

// Keep confirmed build-time links if the API is unreachable or rate limited.
const releases = get('#pobierz[data-release]');
if (releases && location.protocol==='https:' && 'IntersectionObserver' in window) {
  const observer = new IntersectionObserver(entries=>{
    if (!entries.some(entry=>entry.isIntersecting)) return;
    observer.disconnect();
    import('./release.mjs?v=2').then(mod=>mod.refreshDownloads(releases)).catch(()=>{});
  },{rootMargin:'350px 0px'});
  observer.observe(releases);
}

