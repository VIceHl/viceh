// In the page: what a player would see as broken. Returns lines, empty when all is well.
(() => {
  const faults = new Set(), W = innerWidth, H = innerHeight
  const name = node => (node.id ? '#' + node.id : node.tagName.toLowerCase() + (node.classList[0] ? '.' + node.classList[0] : ''))
  const top = [...document.querySelectorAll('dialog[open], [popover]:popover-open, .drawer.open, #palette-drawer.open')].at(-1)
  const scope = top ?? document.body
  const colour = text => { const n = text.match(/[\d.]+/g)?.map(Number); if (!n) return
    if (text.startsWith('color(')) return [n[0] * 255, n[1] * 255, n[2] * 255, n[3] ?? 1]
    return [n[0], n[1], n[2], n[3] ?? 1] }
  const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
  const rgba = css => { if (/^rgba?\(/.test(css)) return colour(css)
    canvas.clearRect(0, 0, 1, 1); canvas.fillStyle = css; canvas.fillRect(0, 0, 1, 1); const p = canvas.getImageData(0, 0, 1, 1).data; return [p[0], p[1], p[2], p[3] / 255] }
  const over = (a, b) => [0, 1, 2].map(i => a[i] * a[3] + b[i] * (1 - a[3])).concat(1)
  const light = c => { const [r, g, b] = c.map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b }
  const texts = []
  const walk = document.createTreeWalker(scope, NodeFilter.SHOW_TEXT)
  while (walk.nextNode()) {
    const node = walk.currentNode, text = node.data.trim(), box = node.parentElement
    if (!text || !box || box.closest('script, style, option, .spoken-value, [aria-hidden=true] svg')) continue
    const style = getComputedStyle(box)
    if (!box.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue
    const range = document.createRange(); range.selectNodeContents(node)
    const full = range.getBoundingClientRect()
    if (!full.width || !full.height || full.width < 2) continue
    let seen = { left: full.left, top: full.top, right: full.right, bottom: full.bottom }, cut = 0, clipper, opacity = 1
    for (let up = box; up; up = up.parentElement) {
      const s = getComputedStyle(up), r = up.getBoundingClientRect()
      opacity *= Number(s.opacity)
      if (s.overflowX !== 'visible' || s.overflowY !== 'visible') {
        const lost = Math.max(r.left - seen.left, seen.right - r.right)
        if (/hidden|clip/.test(s.overflowX) && lost > 1.5 && lost > cut) { cut = lost; clipper = up }
        seen = { left: Math.max(seen.left, r.left), top: Math.max(seen.top, r.top), right: Math.min(seen.right, r.right), bottom: Math.min(seen.bottom, r.bottom) }
      }
      if (s.position === 'fixed') break
    }
    // Scrolled out of sight is no fault; paths may end in dots, their whole is in the title.
    if (seen.bottom - seen.top < 3 || seen.right - seen.left < 1 || seen.top > H || seen.bottom < 0) continue
    const label = `"${text.slice(0, 40)}" in ${name(box)}`
    if (cut && !box.closest('[title], .save-path') && !/[\\/].*[\\/]/.test(text)) faults.add(`cut by ${Math.round(cut)} px: ${label} (${name(clipper)})`)
    if (full.right > W + 1 || full.left < -1) faults.add(`leaves the window: ${label}`)
    const middle = document.elementFromPoint((seen.left + seen.right) / 2, (seen.top + seen.bottom) / 2)
    if (middle && middle !== box && !box.contains(middle) && !middle.contains(box) && getComputedStyle(middle).pointerEvents !== 'none') {
      if (style.pointerEvents !== 'none' && !box.closest('label, button')?.contains(middle)) faults.add(`covered: ${label} by ${name(middle)}`)
      continue
    }
    texts.push({ box, label, ...seen })
    if (box.closest(':disabled, [aria-disabled=true], [inert], .is-dimmed')) continue
    // The mark of the chosen page lies behind the buttons as an element of its own.
    let slab = box.closest('[aria-selected=true]')?.parentElement.querySelector(':scope > .slab')
    if (slab && !slab.checkVisibility()) slab = null
    let back = slab ? rgba(getComputedStyle(slab).backgroundColor) : [0, 0, 0, 0], picture = !!slab && getComputedStyle(slab).backgroundImage !== 'none'
    for (let up = box; up; up = up.parentElement) {
      const s = getComputedStyle(up)
      if (s.backgroundImage !== 'none') { picture = true; break }
      const c = rgba(s.backgroundColor)
      if (c[3]) back = back[3] ? [...over(back, c).slice(0, 3), back[3] + c[3] * (1 - back[3])] : c
      if (back[3] > .99) break
    }
    if (picture) continue
    const base = back[3] > .99 ? back : over(back, [0, 0, 0, 1])
    const ink = rgba(style.color); ink[3] *= opacity
    const a = light(over(ink, base)), b = light(base), ratio = (Math.max(a, b) + .05) / (Math.min(a, b) + .05)
    const size = parseFloat(style.fontSize), large = size >= 24 || size >= 18.6 && Number(style.fontWeight) >= 700
    if (ratio < (large ? 3 : 4.5) - .05) faults.add(`contrast ${ratio.toFixed(1)}: ${label}`)
  }
  for (let i = 0; i < texts.length; i++) for (let j = i + 1; j < texts.length; j++) {
    const a = texts[i], b = texts[j]
    if (a.box === b.box || a.box.contains(b.box) || b.box.contains(a.box)) continue
    if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > 3 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 4) faults.add(`overlap: ${a.label} and ${b.label}`)
  }
  for (const box of [document.documentElement, ...scope.querySelectorAll('*')]) {
    if (box.scrollWidth > box.clientWidth + 1 && box.clientWidth && (box === document.documentElement || /auto|scroll/.test(getComputedStyle(box).overflowX)) && box.checkVisibility()) faults.add(`sideways scroll: ${name(box)} by ${box.scrollWidth - box.clientWidth} px`)
  }
  // One kind of text or control has one size on every page.
  const sizes = { '.setting-row > .setting-info .setting-label, .runtime-title, .play-row h2, .adv-section-title': [16], '.runtime-detail, .play-row p, .setting-desc': [12.5, 14, 15],
    'dialog h2, .side-card > h2, .inspector h2': [18], '.dropdown-group-label': [12], '.btn.sm': [14, 15], '.btn:not(.sm, .launch-group *)': [15], 'h1:not(.play-page *)': [24], '.play-page h1': [34] }
  for (const [kind, allowed] of Object.entries(sizes)) for (const box of scope.querySelectorAll(kind)) {
    const size = parseFloat(getComputedStyle(box).fontSize)
    if (box.checkVisibility() && !box.closest('.bench-page, .palette-drawer, .drawer') && !allowed.includes(size)) faults.add(`${size}px where its kind has ${allowed.join(' or ')}: ${name(box)} ${box.textContent.trim().slice(0, 30)}`)
  }
  for (const row of scope.querySelectorAll('.settings-group .setting-row')) if (row.checkVisibility() && innerWidth >= 1280 && row.offsetHeight < 48) faults.add(`a low row, ${row.offsetHeight}px: ${name(row)}`)
  if (globalThis.pictures) for (const command of pictures.unknown) faults.add(`the stand-in has no answer for ${command}`)
  return [...faults]
})()
