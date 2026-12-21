import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
export const REPO_ROOT = path.resolve(__dirname, '../../..');

// ---------------------------------------------------------------------------
// Minimal pure-JS DOM/Window/Event shim for React 19 (createRoot + React.act)
// ---------------------------------------------------------------------------

class ShimEvent {
  constructor(type, init = {}) {
    this.type = String(type);
    this.bubbles = Boolean(init.bubbles);
    this.cancelable = Boolean(init.cancelable);
    this.composed = Boolean(init.composed);
    this.defaultPrevented = false;
    this.cancelBubble = false;
    this.immediatePropagationStopped = false;
    this.target = null;
    this.currentTarget = null;
    this.eventPhase = 0;
    this.timeStamp = Date.now();
    this.isTrusted = true;
    Object.assign(this, init);
  }
  preventDefault() {
    if (this.cancelable) this.defaultPrevented = true;
  }
  stopPropagation() {
    this.cancelBubble = true;
  }
  stopImmediatePropagation() {
    this.cancelBubble = true;
    this.immediatePropagationStopped = true;
  }
}

class ShimCustomEvent extends ShimEvent {
  constructor(type, init = {}) {
    super(type, init);
    this.detail = init.detail ?? null;
  }
}

class ShimMouseEvent extends ShimEvent {
  constructor(type, init = {}) {
    super(type, { bubbles: true, cancelable: true, ...init });
    this.button = init.button ?? 0;
    this.buttons = init.buttons ?? 0;
    this.clientX = init.clientX ?? 0;
    this.clientY = init.clientY ?? 0;
    this.pageX = init.pageX ?? this.clientX;
    this.pageY = init.pageY ?? this.clientY;
    this.ctrlKey = Boolean(init.ctrlKey);
    this.shiftKey = Boolean(init.shiftKey);
    this.altKey = Boolean(init.altKey);
    this.metaKey = Boolean(init.metaKey);
  }
}

class ShimPointerEvent extends ShimMouseEvent {
  constructor(type, init = {}) {
    super(type, init);
    this.pointerId = init.pointerId ?? 1;
    this.pointerType = init.pointerType ?? 'touch';
    this.isPrimary = init.isPrimary ?? true;
  }
}

class ShimKeyboardEvent extends ShimEvent {
  constructor(type, init = {}) {
    super(type, { bubbles: true, cancelable: true, ...init });
    this.key = init.key ?? '';
    this.code = init.code ?? '';
    this.ctrlKey = Boolean(init.ctrlKey);
    this.shiftKey = Boolean(init.shiftKey);
    this.altKey = Boolean(init.altKey);
    this.metaKey = Boolean(init.metaKey);
    this.repeat = Boolean(init.repeat);
  }
}

class ShimFocusEvent extends ShimEvent {
  constructor(type, init = {}) {
    super(type, init);
    this.relatedTarget = init.relatedTarget ?? null;
  }
}

class ShimInputEvent extends ShimEvent {
  constructor(type, init = {}) {
    super(type, { bubbles: true, ...init });
    this.data = init.data ?? null;
    this.inputType = init.inputType ?? 'insertText';
  }
}

function createClassList(el) {
  const getTokens = () => {
    const raw = el.getAttribute('class') || '';
    return raw.trim() ? raw.trim().split(/\s+/) : [];
  };
  const setTokens = (tokens) => {
    const uniq = Array.from(new Set(tokens.filter(Boolean)));
    el.setAttribute('class', uniq.join(' '));
  };
  return {
    add(...cls) {
      setTokens([...getTokens(), ...cls]);
    },
    remove(...cls) {
      const drop = new Set(cls);
      setTokens(getTokens().filter((t) => !drop.has(t)));
    },
    toggle(c, force) {
      const has = getTokens().includes(c);
      const next = force === undefined ? !has : Boolean(force);
      if (next && !has) this.add(c);
      if (!next && has) this.remove(c);
      return next;
    },
    contains(c) {
      return getTokens().includes(c);
    },
    replace(oldC, newC) {
      setTokens(getTokens().map((t) => (t === oldC ? newC : t)));
    },
    toString() {
      return el.getAttribute('class') || '';
    },
  };
}

function createStyleProxy(el) {
  const map = new Map();
  const norm = (prop) =>
    String(prop).startsWith('--')
      ? String(prop)
      : String(prop).replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);

  const target = {
    setProperty(prop, val) {
      if (val === null || val === undefined || val === '') {
        map.delete(norm(prop));
      } else {
        map.set(norm(prop), String(val));
      }
    },
    getPropertyValue(prop) {
      return map.get(norm(prop)) || '';
    },
    removeProperty(prop) {
      const k = norm(prop);
      const old = map.get(k) || '';
      map.delete(k);
      return old;
    },
    get cssText() {
      return Array.from(map.entries())
        .map(([k, v]) => `${k}: ${v}`)
        .join('; ');
    },
    set cssText(val) {
      map.clear();
      for (const part of String(val || '').split(';')) {
        const idx = part.indexOf(':');
        if (idx > 0) {
          map.set(part.slice(0, idx).trim(), part.slice(idx + 1).trim());
        }
      }
    },
  };

  return new Proxy(target, {
    get(obj, prop) {
      if (prop in obj) return obj[prop];
      if (typeof prop === 'symbol') return undefined;
      return map.get(norm(prop)) || '';
    },
    set(obj, prop, value) {
      if (prop in obj) {
        obj[prop] = value;
        return true;
      }
      if (typeof prop === 'string') {
        obj.setProperty(prop, value);
      }
      return true;
    },
  });
}

function parseSimpleSelectorGroup(sel) {
  // Split selector into simple compound parts separated by whitespace or '>'
  return sel
    .trim()
    .split(/\s*,\s*/)
    .map((branch) => branch.trim())
    .filter(Boolean);
}

function matchesSingleCompound(el, compound) {
  if (!el || el.nodeType !== 1) return false;
  let rest = compound.trim();
  if (!rest) return false;

  // Tag at start
  const tagMatch = rest.match(/^([a-zA-Z0-9_-]+|\*)/);
  if (tagMatch) {
    const tag = tagMatch[1];
    if (tag !== '*' && el.tagName.toLowerCase() !== tag.toLowerCase()) {
      return false;
    }
    rest = rest.slice(tag.length);
  }

  while (rest.length > 0) {
    if (rest[0] === '#') {
      const m = rest.match(/^#([a-zA-Z0-9_-]+)/);
      if (!m) return false;
      if (el.id !== m[1]) return false;
      rest = rest.slice(m[0].length);
    } else if (rest[0] === '.') {
      const m = rest.match(/^\.([a-zA-Z0-9_-]+)/);
      if (!m) return false;
      if (!el.classList.contains(m[1])) return false;
      rest = rest.slice(m[0].length);
    } else if (rest[0] === '[') {
      const m = rest.match(
        /^\[([a-zA-Z0-9_:-]+)(?:([*^$~]?=)(?:"([^"]*)"|'([^']*)'|([^\]]*)))?\]/
      );
      if (!m) return false;
      const attrName = m[1];
      const op = m[2];
      const expected = m[3] ?? m[4] ?? m[5];
      if (!el.hasAttribute(attrName)) return false;
      if (op && expected !== undefined) {
        const actual = el.getAttribute(attrName) || '';
        if (op === '=' && actual !== expected) return false;
        if (op === '*=' && !actual.includes(expected)) return false;
        if (op === '^=' && !actual.startsWith(expected)) return false;
        if (op === '$=' && !actual.endsWith(expected)) return false;
        if (op === '~=' && !actual.split(/\s+/).includes(expected)) return false;
      }
      rest = rest.slice(m[0].length);
    } else {
      return false;
    }
  }
  return true;
}

function matchesSelector(el, selector) {
  const branches = parseSimpleSelectorGroup(selector);
  for (const branch of branches) {
    const parts = branch.split(/\s+/).filter(Boolean);
    if (parts.length === 0) continue;
    const last = parts[parts.length - 1];
    if (!matchesSingleCompound(el, last)) continue;
    let cur = el.parentElement;
    let idx = parts.length - 2;
    while (idx >= 0 && cur) {
      if (parts[idx] === '>') {
        idx -= 1;
        continue;
      }
      if (matchesSingleCompound(cur, parts[idx])) {
        idx -= 1;
      }
      cur = cur.parentElement;
    }
    if (idx < 0) return true;
  }
  return false;
}

class ShimNode {
  constructor(nodeType, nodeName, ownerDocument) {
    this.nodeType = nodeType;
    this.nodeName = nodeName;
    this.ownerDocument = ownerDocument;
    this.parentNode = null;
    this.childNodes = [];
    this._listeners = new Map();
  }

  get parentElement() {
    return this.parentNode && this.parentNode.nodeType === 1 ? this.parentNode : null;
  }

  get firstChild() {
    return this.childNodes[0] || null;
  }

  get lastChild() {
    return this.childNodes[this.childNodes.length - 1] || null;
  }

  get nextSibling() {
    if (!this.parentNode) return null;
    const siblings = this.parentNode.childNodes;
    const i = siblings.indexOf(this);
    return i >= 0 && i + 1 < siblings.length ? siblings[i + 1] : null;
  }

  get previousSibling() {
    if (!this.parentNode) return null;
    const siblings = this.parentNode.childNodes;
    const i = siblings.indexOf(this);
    return i > 0 ? siblings[i - 1] : null;
  }

  get isConnected() {
    let cur = this;
    while (cur) {
      if (cur === this.ownerDocument) return true;
      cur = cur.parentNode;
    }
    return false;
  }

  contains(other) {
    let cur = other;
    while (cur) {
      if (cur === this) return true;
      cur = cur.parentNode;
    }
    return false;
  }

  appendChild(child) {
    return this.insertBefore(child, null);
  }

  insertBefore(newNode, refNode) {
    if (newNode.nodeType === 11) {
      const children = [...newNode.childNodes];
      for (const c of children) {
        this.insertBefore(c, refNode);
      }
      return newNode;
    }
    if (newNode.parentNode) {
      newNode.parentNode.removeChild(newNode);
    }
    newNode.parentNode = this;
    if (refNode) {
      const idx = this.childNodes.indexOf(refNode);
      if (idx >= 0) {
        this.childNodes.splice(idx, 0, newNode);
        return newNode;
      }
    }
    this.childNodes.push(newNode);
    return newNode;
  }

  removeChild(child) {
    const idx = this.childNodes.indexOf(child);
    if (idx >= 0) {
      this.childNodes.splice(idx, 1);
      child.parentNode = null;
    }
    return child;
  }

  replaceChild(newChild, oldChild) {
    this.insertBefore(newChild, oldChild);
    return this.removeChild(oldChild);
  }

  remove() {
    if (this.parentNode) {
      this.parentNode.removeChild(this);
    }
  }

  addEventListener(type, fn) {
    if (typeof fn !== 'function') return;
    if (!this._listeners.has(type)) this._listeners.set(type, new Set());
    this._listeners.get(type).add(fn);
  }

  removeEventListener(type, fn) {
    this._listeners.get(type)?.delete(fn);
  }

  dispatchEvent(evt) {
    evt.target = evt.target || this;
    const path = [];
    let cur = this;
    while (cur) {
      path.push(cur);
      cur = cur.parentNode;
    }
    if (this.ownerDocument && !path.includes(this.ownerDocument)) {
      // Only bubble to document if connected, or if this === document
    }

    for (let i = 0; i < path.length; i++) {
      const targetNode = path[i];
      if (i > 0 && !evt.bubbles) break;
      evt.currentTarget = targetNode;
      evt.eventPhase = i === 0 ? 2 : 3;
      const listeners = targetNode._listeners.get(evt.type);
      if (listeners) {
        for (const fn of Array.from(listeners)) {
          fn.call(targetNode, evt);
          if (evt.immediatePropagationStopped) break;
        }
      }
      if (evt.cancelBubble) break;
    }

    // Also notify window listeners for connected bubbling events
    if (!evt.cancelBubble && evt.bubbles && this.ownerDocument?._window) {
      const win = this.ownerDocument._window;
      const winListeners = win._listeners?.get(evt.type);
      if (winListeners) {
        evt.currentTarget = win;
        for (const fn of Array.from(winListeners)) {
          fn.call(win, evt);
          if (evt.immediatePropagationStopped) break;
        }
      }
    }

    return !evt.defaultPrevented;
  }

  cloneNode(deep = false) {
    const copy = new ShimNode(this.nodeType, this.nodeName, this.ownerDocument);
    if (deep) {
      for (const c of this.childNodes) copy.appendChild(c.cloneNode(true));
    }
    return copy;
  }

  get textContent() {
    if (this.nodeType === 3 || this.nodeType === 8) return this._text || '';
    return this.childNodes.map((c) => c.textContent).join('');
  }

  set textContent(val) {
    if (this.nodeType === 3 || this.nodeType === 8) {
      this._text = String(val ?? '');
      return;
    }
    while (this.childNodes.length) {
      this.removeChild(this.childNodes[0]);
    }
    const str = String(val ?? '');
    if (str.length > 0) {
      this.appendChild(this.ownerDocument.createTextNode(str));
    }
  }
}

class ShimText extends ShimNode {
  constructor(text, ownerDocument) {
    super(3, '#text', ownerDocument);
    this._text = String(text ?? '');
  }
  get data() {
    return this._text;
  }
  set data(v) {
    this._text = String(v ?? '');
  }
  get nodeValue() {
    return this._text;
  }
  set nodeValue(v) {
    this._text = String(v ?? '');
  }
  cloneNode() {
    return new ShimText(this._text, this.ownerDocument);
  }
}

class ShimComment extends ShimNode {
  constructor(text, ownerDocument) {
    super(8, '#comment', ownerDocument);
    this._text = String(text ?? '');
  }
  get data() {
    return this._text;
  }
  set data(v) {
    this._text = String(v ?? '');
  }
  cloneNode() {
    return new ShimComment(this._text, this.ownerDocument);
  }
}

class ShimDocumentFragment extends ShimNode {
  constructor(ownerDocument) {
    super(11, '#document-fragment', ownerDocument);
  }
}

class ShimElement extends ShimNode {
  constructor(tagName, ownerDocument, namespaceURI = 'http://www.w3.org/1999/xhtml') {
    super(1, tagName.toUpperCase(), ownerDocument);
    this.tagName = namespaceURI === 'http://www.w3.org/1999/xhtml' ? tagName.toUpperCase() : tagName;
    this.localName = tagName.toLowerCase();
    this.namespaceURI = namespaceURI;
    this._attrs = new Map();
    this.style = createStyleProxy(this);
    this.classList = createClassList(this);
    this._pointerCaptures = new Set();
    this.scrollTop = 0;
    this.scrollLeft = 0;
    this.dataset = new Proxy(
      {},
      {
        get: (_t, key) => {
          if (typeof key !== 'string') return undefined;
          const attr = 'data-' + key.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);
          return this.getAttribute(attr) ?? undefined;
        },
        set: (_t, key, val) => {
          if (typeof key === 'string') {
            const attr = 'data-' + key.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`);
            this.setAttribute(attr, String(val));
          }
          return true;
        },
      }
    );
  }

  get children() {
    return this.childNodes.filter((c) => c.nodeType === 1);
  }

  get firstElementChild() {
    return this.children[0] || null;
  }

  get lastElementChild() {
    const ch = this.children;
    return ch[ch.length - 1] || null;
  }

  get id() {
    return this.getAttribute('id') || '';
  }
  set id(v) {
    this.setAttribute('id', String(v ?? ''));
  }

  get className() {
    return this.getAttribute('class') || '';
  }
  set className(v) {
    this.setAttribute('class', String(v ?? ''));
  }

  get disabled() {
    return this.hasAttribute('disabled');
  }
  set disabled(v) {
    if (v) this.setAttribute('disabled', '');
    else this.removeAttribute('disabled');
  }

  get innerText() {
    return this.textContent;
  }
  set innerText(v) {
    this.textContent = v;
  }

  get innerHTML() {
    return this.childNodes
      .map((c) => {
        if (c.nodeType === 3) return c.textContent;
        if (c.nodeType === 1) {
          const attrs = Array.from(c._attrs.entries())
            .map(([k, v]) => ` ${k}="${String(v).replace(/"/g, '&quot;')}"`)
            .join('');
          return `<${c.localName}${attrs}>${c.innerHTML}</${c.localName}>`;
        }
        return '';
      })
      .join('');
  }
  set innerHTML(html) {
    while (this.childNodes.length) {
      this.removeChild(this.childNodes[0]);
    }
    const s = String(html ?? '');
    if (s.trim()) {
      this.appendChild(this.ownerDocument.createTextNode(s.replace(/<[^>]+>/g, '')));
    }
  }

  setAttribute(name, value) {
    this._attrs.set(String(name), String(value));
  }
  getAttribute(name) {
    return this._attrs.has(String(name)) ? this._attrs.get(String(name)) : null;
  }
  hasAttribute(name) {
    return this._attrs.has(String(name));
  }
  removeAttribute(name) {
    this._attrs.delete(String(name));
  }
  setAttributeNS(_ns, name, value) {
    this.setAttribute(name, value);
  }
  getAttributeNS(_ns, name) {
    return this.getAttribute(name);
  }
  removeAttributeNS(_ns, name) {
    this.removeAttribute(name);
  }
  hasAttributeNS(_ns, name) {
    return this.hasAttribute(name);
  }

  get clientWidth() {
    return this.ownerDocument?._window?.innerWidth ?? 390;
  }
  get clientHeight() {
    return this.ownerDocument?._window?.innerHeight ?? 600;
  }
  get offsetWidth() {
    return this.clientWidth;
  }
  get offsetHeight() {
    return this.clientHeight;
  }
  get scrollWidth() {
    return this.clientWidth;
  }
  get scrollHeight() {
    return this.clientHeight;
  }

  getBoundingClientRect() {
    const w = this.clientWidth;
    const h = this.clientHeight;
    return {
      x: 0,
      y: 0,
      top: 0,
      left: 0,
      right: w,
      bottom: h,
      width: w,
      height: h,
      toJSON() {
        return this;
      },
    };
  }

  focus() {
    if (this.ownerDocument) {
      const prev = this.ownerDocument.activeElement;
      this.ownerDocument.activeElement = this;
      if (prev && prev !== this) {
        prev.dispatchEvent(new ShimFocusEvent('blur', { relatedTarget: this }));
        prev.dispatchEvent(new ShimFocusEvent('focusout', { bubbles: true, relatedTarget: this }));
      }
      this.dispatchEvent(new ShimFocusEvent('focus', { relatedTarget: prev }));
      this.dispatchEvent(new ShimFocusEvent('focusin', { bubbles: true, relatedTarget: prev }));
    }
  }

  blur() {
    if (this.ownerDocument && this.ownerDocument.activeElement === this) {
      this.ownerDocument.activeElement = this.ownerDocument.body;
      this.dispatchEvent(new ShimFocusEvent('blur'));
      this.dispatchEvent(new ShimFocusEvent('focusout', { bubbles: true }));
    }
  }

  click() {
    if (this.disabled) return;
    this.dispatchEvent(new ShimMouseEvent('click', { bubbles: true, cancelable: true }));
  }

  scrollIntoView() {}
  setPointerCapture(id) {
    this._pointerCaptures.add(id);
  }
  releasePointerCapture(id) {
    this._pointerCaptures.delete(id);
  }
  hasPointerCapture(id) {
    return this._pointerCaptures.has(id);
  }

  matches(sel) {
    return matchesSelector(this, sel);
  }

  closest(sel) {
    let cur = this;
    while (cur && cur.nodeType === 1) {
      if (matchesSelector(cur, sel)) return cur;
      cur = cur.parentElement;
    }
    return null;
  }

  querySelectorAll(sel) {
    const results = [];
    const walk = (node) => {
      for (const ch of node.childNodes) {
        if (ch.nodeType === 1) {
          if (matchesSelector(ch, sel)) results.push(ch);
          walk(ch);
        }
      }
    };
    walk(this);
    return results;
  }

  querySelector(sel) {
    return this.querySelectorAll(sel)[0] || null;
  }

  getElementsByTagName(tag) {
    const lower = tag.toLowerCase();
    const out = [];
    const walk = (node) => {
      for (const ch of node.childNodes) {
        if (ch.nodeType === 1) {
          if (lower === '*' || ch.localName === lower) out.push(ch);
          walk(ch);
        }
      }
    };
    walk(this);
    return out;
  }

  getElementsByClassName(cls) {
    return this.querySelectorAll(`.${cls}`);
  }

  cloneNode(deep = false) {
    const copy = this.ownerDocument.createElementNS(this.namespaceURI, this.localName);
    for (const [k, v] of this._attrs.entries()) copy._attrs.set(k, v);
    if (deep) {
      for (const c of this.childNodes) copy.appendChild(c.cloneNode(true));
    }
    return copy;
  }
}

class ShimHTMLElement extends ShimElement {
  get href() {
    return this.getAttribute('href') || '';
  }
  set href(v) {
    this.setAttribute('href', String(v ?? ''));
  }
  get download() {
    return this.getAttribute('download') || '';
  }
  set download(v) {
    this.setAttribute('download', String(v ?? ''));
  }
  get spellcheck() {
    return this.getAttribute('spellcheck') !== 'false';
  }
  set spellcheck(v) {
    this.setAttribute('spellcheck', v ? 'true' : 'false');
  }
}
class ShimSVGElement extends ShimElement {
  constructor(tagName, ownerDocument) {
    super(tagName, ownerDocument, 'http://www.w3.org/2000/svg');
  }
  getBBox() {
    return { x: 0, y: 0, width: 100, height: 100 };
  }
  getScreenCTM() {
    return { a: 1, b: 0, c: 0, d: 1, e: 0, f: 0, inverse() { return this; } };
  }
}

class ShimHTMLInputElement extends ShimHTMLElement {
  constructor(ownerDocument) {
    super('input', ownerDocument);
    this._value = '';
    this._checked = false;
    this.selectionStart = 0;
    this.selectionEnd = 0;
    this.files = null;
  }
  get value() {
    return this._value;
  }
  set value(v) {
    this._value = String(v ?? '');
    this.selectionStart = this._value.length;
    this.selectionEnd = this._value.length;
  }
  get checked() {
    return this._checked;
  }
  set checked(v) {
    this._checked = Boolean(v);
  }
  get type() {
    return this.getAttribute('type') || 'text';
  }
  set type(v) {
    this.setAttribute('type', String(v));
  }
  setSelectionRange(start, end) {
    this.selectionStart = start;
    this.selectionEnd = end;
  }
}

class ShimHTMLTextAreaElement extends ShimHTMLElement {
  constructor(ownerDocument) {
    super('textarea', ownerDocument);
    this._value = null;
    this.selectionStart = 0;
    this.selectionEnd = 0;
  }
  get defaultValue() {
    return this.textContent;
  }
  set defaultValue(v) {
    this.textContent = String(v ?? '');
  }
  get value() {
    return this._value !== null ? this._value : this.defaultValue;
  }
  set value(v) {
    this._value = String(v ?? '');
    this.selectionStart = this._value.length;
    this.selectionEnd = this._value.length;
  }
  setSelectionRange(start, end) {
    this.selectionStart = start;
    this.selectionEnd = end;
  }
}

class ShimHTMLSelectElement extends ShimHTMLElement {
  constructor(ownerDocument) {
    super('select', ownerDocument);
    this._value = '';
  }
  get value() {
    if (this._value) return this._value;
    const opt = this.querySelector('option');
    return opt ? opt.value : '';
  }
  set value(v) {
    this._value = String(v ?? '');
  }
  get options() {
    return this.querySelectorAll('option');
  }
}

class ShimHTMLOptionElement extends ShimHTMLElement {
  constructor(ownerDocument) {
    super('option', ownerDocument);
    this._value = null;
    this.selected = false;
  }
  get value() {
    if (this._value !== null) return this._value;
    if (this.hasAttribute('value')) return this.getAttribute('value');
    return this.textContent;
  }
  set value(v) {
    this._value = String(v ?? '');
  }
}

class ShimDocument extends ShimNode {
  constructor(win) {
    super(9, '#document', null);
    this.ownerDocument = this;
    this._window = win;
    this.documentElement = new ShimHTMLElement('html', this);
    this.head = new ShimHTMLElement('head', this);
    this.body = new ShimHTMLElement('body', this);
    this.documentElement.appendChild(this.head);
    this.documentElement.appendChild(this.body);
    this.appendChild(this.documentElement);
    this.activeElement = this.body;
    this.readyState = 'complete';
    this.visibilityState = 'visible';
    this.oninput = null;
    this.onchange = null;
    this.onclick = null;
    this.onkeydown = null;
    this.onkeyup = null;
    this.onmousedown = null;
    this.onmouseup = null;
    this.onpointerdown = null;
    this.onpointerup = null;
  }

  get defaultView() {
    return this._window;
  }

  createElement(tag) {
    const t = String(tag).toLowerCase();
    if (t === 'input') return new ShimHTMLInputElement(this);
    if (t === 'textarea') return new ShimHTMLTextAreaElement(this);
    if (t === 'select') return new ShimHTMLSelectElement(this);
    if (t === 'option') return new ShimHTMLOptionElement(this);
    return new ShimHTMLElement(t, this);
  }

  createElementNS(ns, tag) {
    if (ns === 'http://www.w3.org/2000/svg') {
      return new ShimSVGElement(tag, this);
    }
    return this.createElement(tag);
  }

  createTextNode(text) {
    return new ShimText(text, this);
  }

  createComment(text) {
    return new ShimComment(text, this);
  }

  createDocumentFragment() {
    return new ShimDocumentFragment(this);
  }

  getElementById(id) {
    return this.documentElement.querySelector(`#${id}`);
  }

  querySelector(sel) {
    return this.documentElement.querySelector(sel);
  }

  querySelectorAll(sel) {
    return this.documentElement.querySelectorAll(sel);
  }

  getElementsByTagName(tag) {
    return this.documentElement.getElementsByTagName(tag);
  }

  getElementsByClassName(cls) {
    return this.documentElement.getElementsByClassName(cls);
  }
}

class ShimStorage {
  constructor() {
    this._map = new Map();
  }
  get length() {
    return this._map.size;
  }
  key(i) {
    return Array.from(this._map.keys())[i] ?? null;
  }
  getItem(k) {
    return this._map.has(String(k)) ? this._map.get(String(k)) : null;
  }
  setItem(k, v) {
    this._map.set(String(k), String(v));
  }
  removeItem(k) {
    this._map.delete(String(k));
  }
  clear() {
    this._map.clear();
  }
}

const origSetTimeout = globalThis.setTimeout.bind(globalThis);
const origClearTimeout = globalThis.clearTimeout.bind(globalThis);
const origSetInterval = globalThis.setInterval.bind(globalThis);
const origClearInterval = globalThis.clearInterval.bind(globalThis);

let activeShim = null;
let nextRafId = 1;

export function installDomShim({ width = 390, height = 844 } = {}) {
  const prevActiveShim = activeShim;
  const shimState = {
    restored: false,
    pendingTimeouts: new Set(),
    pendingIntervals: new Set(),
    pendingRafs: new Map(),
    resizeObservers: new Set(),
  };
  activeShim = shimState;

  const trackedSetTimeout = (fn, delay, ...args) => {
    if (shimState.restored) {
      const dead = origSetTimeout(() => {}, 0);
      origClearTimeout(dead);
      return dead;
    }
    const handle = origSetTimeout((...cbArgs) => {
      shimState.pendingTimeouts.delete(handle);
      if (shimState.restored) return;
      if (typeof fn === 'function') {
        return fn(...cbArgs);
      }
    }, delay, ...args);
    shimState.pendingTimeouts.add(handle);
    return handle;
  };

  const trackedClearTimeout = (handle) => {
    shimState.pendingTimeouts.delete(handle);
    origClearTimeout(handle);
  };

  const trackedSetInterval = (fn, delay, ...args) => {
    if (shimState.restored) {
      const dead = origSetInterval(() => {}, 60000);
      origClearInterval(dead);
      return dead;
    }
    const handle = origSetInterval((...cbArgs) => {
      if (shimState.restored) {
        shimState.pendingIntervals.delete(handle);
        origClearInterval(handle);
        return;
      }
      if (typeof fn === 'function') {
        return fn(...cbArgs);
      }
    }, delay, ...args);
    shimState.pendingIntervals.add(handle);
    return handle;
  };

  const trackedClearInterval = (handle) => {
    shimState.pendingIntervals.delete(handle);
    origClearInterval(handle);
  };

  const scheduleRafOnOwner = (owner, cb) => {
    const rafId = nextRafId++;
    const handle = origSetTimeout(() => {
      owner.pendingRafs.delete(rafId);
      if (owner.restored) return;
      cb(Date.now());
    }, 0);
    owner.pendingRafs.set(rafId, handle);
    return rafId;
  };

  const saved = new Map();
  const setGlobal = (key, val) => {
    if (!saved.has(key)) {
      saved.set(key, Object.getOwnPropertyDescriptor(globalThis, key) ?? null);
    }
    Object.defineProperty(globalThis, key, {
      value: val,
      configurable: true,
      writable: true,
      enumerable: true,
    });
  };

  const listeners = new Map();
  const openedUrls = [];
  const downloads = [];
  const blobContents = new Map();
  let nextBlobId = 1;

  const win = {
    innerWidth: width,
    innerHeight: height,
    devicePixelRatio: 2,
    _listeners: listeners,
    location: {
      href: 'http://localhost:3000/',
      origin: 'http://localhost:3000',
      pathname: '/',
      search: '',
      hash: '',
    },
    navigator: {
      userAgent: 'Mozilla/5.0 (Linux; Android 14; WorldTreeMobile) AppleWebKit/537.36',
      language: 'zh-CN',
      clipboard: {
        writeText: async () => {},
      },
    },
    setTimeout: trackedSetTimeout,
    clearTimeout: trackedClearTimeout,
    setInterval: trackedSetInterval,
    clearInterval: trackedClearInterval,
    requestAnimationFrame: (cb) => {
      const owner = shimState.restored ? activeShim : shimState;
      if (!owner || owner.restored || typeof cb !== 'function') return 0;
      return scheduleRafOnOwner(owner, cb);
    },
    cancelAnimationFrame: (id) => {
      if (!id) return;
      for (const owner of [shimState, activeShim]) {
        if (!owner) continue;
        const handle = owner.pendingRafs.get(id);
        if (handle !== undefined) {
          owner.pendingRafs.delete(id);
          origClearTimeout(handle);
          return;
        }
      }
    },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, new Set());
      listeners.get(type).add(fn);
    },
    removeEventListener(type, fn) {
      listeners.get(type)?.delete(fn);
    },
    dispatchEvent(evt) {
      const set = listeners.get(evt.type);
      if (set) {
        for (const fn of Array.from(set)) fn.call(win, evt);
      }
      return true;
    },
    matchMedia: (query) => ({
      matches: query.includes('max-width') ? width <= 768 : false,
      media: query,
      addEventListener() {},
      removeEventListener() {},
      addListener() {},
      removeListener() {},
    }),
    getComputedStyle: () => ({
      getPropertyValue: () => '',
      transform: 'none',
      width: `${width}px`,
      height: `${height}px`,
    }),
    open: (url) => {
      openedUrls.push(String(url));
      return null;
    },
    __openedUrls: openedUrls,
    __downloads: downloads,
    __blobContents: blobContents,
  };

  const doc = new ShimDocument(win);
  win.document = doc;
  win.window = win;
  win.self = win;
  Object.setPrototypeOf(win, globalThis);
  const localStorage = new ShimStorage();
  win.localStorage = localStorage;

  // Capture <a download> clicks
  doc.addEventListener('click', (evt) => {
    const t = evt.target;
    if (t && t.localName === 'a' && t.hasAttribute('download')) {
      const href = t.getAttribute('href') || '';
      downloads.push({
        filename: t.getAttribute('download'),
        href,
        content: blobContents.get(href) || null,
      });
    }
  });

  // Ensure URL.createObjectURL / revokeObjectURL exist and capture blobs
  const OrigURL = globalThis.URL;
  const origCreateObj = OrigURL.createObjectURL;
  const origRevokeObj = OrigURL.revokeObjectURL;
  OrigURL.createObjectURL = (blob) => {
    const id = `blob:worldtree-shim/${nextBlobId++}`;
    if (blob && typeof blob.text === 'function') {
      // Best-effort sync capture if Blob parts are available, plus async fallback
      blob.text().then((txt) => blobContents.set(id, txt)).catch(() => {});
    }
    return id;
  };
  OrigURL.revokeObjectURL = () => {};

  class ShimResizeObserver {
    constructor(cb) {
      this.cb = cb;
      this._disconnected = false;
      this._timers = new Set();
      shimState.resizeObservers.add(this);
    }
    observe(target) {
      if (this._disconnected || shimState.restored || typeof this.cb !== 'function') return;
      const timer = trackedSetTimeout(() => {
        this._timers.delete(timer);
        if (this._disconnected || shimState.restored) return;
        this.cb([{ target, contentRect: { width, height: 420 } }], this);
      }, 0);
      this._timers.add(timer);
    }
    unobserve() {}
    disconnect() {
      this._disconnected = true;
      for (const timer of this._timers) {
        trackedClearTimeout(timer);
      }
      this._timers.clear();
      shimState.resizeObservers.delete(this);
    }
  }

  class ShimMutationObserver {
    observe() {}
    disconnect() {}
    takeRecords() {
      return [];
    }
  }

  class ShimIntersectionObserver {
    observe() {}
    unobserve() {}
    disconnect() {}
  }

  class ShimDOMMatrix {
    constructor() {
      this.a = 1;
      this.b = 0;
      this.c = 0;
      this.d = 1;
      this.e = 0;
      this.f = 0;
      this.m11 = 1;
      this.m22 = 1;
      this.m41 = 0;
      this.m42 = 0;
    }
  }

  class ShimHTMLIFrameElement extends ShimHTMLElement {}
  class ShimShadowRoot extends ShimDocumentFragment {}

  const domExports = {
    Node: ShimNode,
    Element: ShimElement,
    HTMLElement: ShimHTMLElement,
    SVGElement: ShimSVGElement,
    HTMLInputElement: ShimHTMLInputElement,
    HTMLTextAreaElement: ShimHTMLTextAreaElement,
    HTMLSelectElement: ShimHTMLSelectElement,
    HTMLOptionElement: ShimHTMLOptionElement,
    HTMLIFrameElement: ShimHTMLIFrameElement,
    ShadowRoot: ShimShadowRoot,
    Text: ShimText,
    Comment: ShimComment,
    DocumentFragment: ShimDocumentFragment,
    Event: ShimEvent,
    CustomEvent: ShimCustomEvent,
    MouseEvent: ShimMouseEvent,
    PointerEvent: ShimPointerEvent,
    KeyboardEvent: ShimKeyboardEvent,
    FocusEvent: ShimFocusEvent,
    InputEvent: ShimInputEvent,
    ResizeObserver: ShimResizeObserver,
    MutationObserver: ShimMutationObserver,
    IntersectionObserver: ShimIntersectionObserver,
    DOMMatrix: ShimDOMMatrix,
    DOMMatrixReadOnly: ShimDOMMatrix,
  };
  Object.assign(win, domExports);

  setGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setGlobal('window', win);
  setGlobal('document', doc);
  setGlobal('self', win);
  setGlobal('navigator', win.navigator);
  setGlobal('location', win.location);
  setGlobal('localStorage', localStorage);
  for (const [k, v] of Object.entries(domExports)) {
    setGlobal(k, v);
  }
  setGlobal('getComputedStyle', win.getComputedStyle);
  setGlobal('setTimeout', trackedSetTimeout);
  setGlobal('clearTimeout', trackedClearTimeout);
  setGlobal('setInterval', trackedSetInterval);
  setGlobal('clearInterval', trackedClearInterval);
  setGlobal('requestAnimationFrame', win.requestAnimationFrame);
  setGlobal('cancelAnimationFrame', win.cancelAnimationFrame);

  return {
    window: win,
    document: doc,
    localStorage,
    openedUrls,
    downloads,
    blobContents,
    restore() {
      shimState.restored = true;
      if (activeShim === shimState) {
        activeShim = prevActiveShim && !prevActiveShim.restored ? prevActiveShim : null;
      }
      for (const obs of Array.from(shimState.resizeObservers)) {
        obs.disconnect();
      }
      for (const handle of shimState.pendingTimeouts) {
        origClearTimeout(handle);
      }
      shimState.pendingTimeouts.clear();
      for (const handle of shimState.pendingIntervals) {
        origClearInterval(handle);
      }
      shimState.pendingIntervals.clear();
      for (const handle of shimState.pendingRafs.values()) {
        origClearTimeout(handle);
      }
      shimState.pendingRafs.clear();

      OrigURL.createObjectURL = origCreateObj;
      OrigURL.revokeObjectURL = origRevokeObj;
      for (const [k, desc] of saved.entries()) {
        if (desc === null) {
          delete globalThis[k];
        } else {
          Object.defineProperty(globalThis, k, desc);
        }
      }
    },
  };
}

// ---------------------------------------------------------------------------
// React DOM Test Interaction Helpers
// ---------------------------------------------------------------------------

export function setControlValue(el, nextValue, caretPos = null) {
  const tag = el.localName;
  const proto =
    tag === 'textarea'
      ? globalThis.HTMLTextAreaElement.prototype
      : tag === 'select'
        ? globalThis.HTMLSelectElement.prototype
        : globalThis.HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(proto, 'value')?.set;
  if (setter) {
    setter.call(el, nextValue);
  } else {
    el.value = nextValue;
  }
  if (typeof el.setSelectionRange === 'function') {
    const pos = caretPos === null ? String(nextValue).length : caretPos;
    el.setSelectionRange(pos, pos);
  }
  el.dispatchEvent(new globalThis.InputEvent('input', { bubbles: true, data: String(nextValue) }));
  el.dispatchEvent(new globalThis.Event('change', { bubbles: true }));
}

export function clickElement(el) {
  el.dispatchEvent(new globalThis.MouseEvent('mousedown', { bubbles: true, cancelable: true }));
  el.dispatchEvent(new globalThis.MouseEvent('mouseup', { bubbles: true, cancelable: true }));
  el.click();
}

export function mouseDownElement(el) {
  el.dispatchEvent(new globalThis.MouseEvent('mousedown', { bubbles: true, cancelable: true }));
}

export function pressKey(el, key) {
  el.dispatchEvent(new globalThis.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
  el.dispatchEvent(new globalThis.KeyboardEvent('keyup', { key, bubbles: true, cancelable: true }));
}

export function findByText(container, textOrRegex, tagSelector = '*') {
  const all = container.querySelectorAll(tagSelector);
  const matches = [];
  for (const el of all) {
    const txt = (el.textContent || '').trim();
    if (typeof textOrRegex === 'string' ? txt.includes(textOrRegex) : textOrRegex.test(txt)) {
      matches.push(el);
    }
  }
  return matches;
}

export function findButton(container, textOrRegex) {
  const buttons = container.querySelectorAll('button');
  for (const btn of buttons) {
    const txt = (btn.textContent || '').trim();
    const aria = btn.getAttribute('aria-label') || '';
    if (typeof textOrRegex === 'string') {
      if (txt.includes(textOrRegex) || aria === textOrRegex) return btn;
    } else if (textOrRegex.test(txt) || textOrRegex.test(aria)) {
      return btn;
    }
  }
  return null;
}

export function createTempDir(prefix = 'worldtree_web_e2e_') {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

export function removeTempDir(dirPath) {
  if (!dirPath) return;
  fs.rmSync(dirPath, { recursive: true, force: true });
}

// ---------------------------------------------------------------------------
// Real Rust Tauri IPC Harness Client (JSON over stdio)
// ---------------------------------------------------------------------------

export function resolveTauriHarnessBin() {
  for (const envKey of ['TAURI_IPC_HARNESS_BIN', 'WORLDTREE_TAURI_HARNESS_BIN']) {
    if (process.env[envKey] && fs.existsSync(process.env[envKey])) {
      return process.env[envKey];
    }
  }
  const candidates = [
    path.join(REPO_ROOT, 'tests/e2e/tauri/target/debug/tauri_ipc_harness'),
    path.join(REPO_ROOT, 'tests/e2e/tauri/target/release/tauri_ipc_harness'),
    path.join(REPO_ROOT, 'target/debug/tauri_ipc_harness'),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  throw new Error(
    `tauri_ipc_harness binary not found (checked: ${candidates.join(', ')})`
  );
}

export function startTauriIpcBridge({ appDataDir, exportDir }) {
  const bin = resolveTauriHarnessBin();
  const child = spawn(bin, ['--app-data-dir', appDataDir, '--export-dir', exportDir], {
    cwd: REPO_ROOT,
    stdio: ['pipe', 'pipe', 'pipe'],
  });

  const pending = new Map();
  const eventListeners = new Map();
  const invokedCommands = [];
  let nextReqId = 1;
  let nextCbId = 1;
  const callbacks = new Map();
  const eventIdMap = new Map();
  let nextEventId = 1;

  let stderrBuf = '';
  child.stderr.on('data', (d) => {
    stderrBuf += d.toString('utf8');
  });

  const rl = readline.createInterface({ input: child.stdout });
  rl.on('line', (line) => {
    const trimmed = line.trim();
    if (!trimmed) return;
    let msg;
    try {
      msg = JSON.parse(trimmed);
    } catch {
      return;
    }
    if (msg.type === 'event') {
      const set = eventListeners.get(msg.event);
      if (set) {
        for (const cb of set) cb({ payload: msg.payload });
      }
      return;
    }
    if (msg.type === 'response') {
      const entry = pending.get(msg.id);
      if (!entry) return;
      pending.delete(msg.id);
      if (msg.ok) entry.resolve(msg.result);
      else entry.reject(msg.error);
    }
  });

  child.on('exit', (code) => {
    for (const [, entry] of pending.entries()) {
      entry.reject(new Error(`tauri_ipc_harness exited (${code}): ${stderrBuf}`));
    }
    pending.clear();
  });

  const invoke = async (cmd, args = {}) => {
    invokedCommands.push(cmd);
    if (cmd === 'plugin:event|listen') {
      const evtName = args.event;
      const cb = callbacks.get(args.handler);
      if (evtName && cb) {
        if (!eventListeners.has(evtName)) eventListeners.set(evtName, new Set());
        eventListeners.get(evtName).add(cb);
      }
      const eid = nextEventId++;
      eventIdMap.set(eid, { evtName, cb });
      return eid;
    }
    if (cmd === 'plugin:event|unlisten') {
      const rec = eventIdMap.get(args.eventId);
      if (rec && rec.evtName && rec.cb) {
        eventListeners.get(rec.evtName)?.delete(rec.cb);
      }
      eventIdMap.delete(args.eventId);
      return null;
    }

    const id = nextReqId++;
    return new Promise((resolve, reject) => {
      pending.set(id, { resolve, reject });
      child.stdin.write(`${JSON.stringify({ id, cmd, args })}\n`);
    });
  };

  const tauriInternals = {
    invoke,
    transformCallback: (fn) => {
      const id = nextCbId++;
      callbacks.set(id, fn);
      return id;
    },
  };

  return {
    tauriInternals,
    invokedCommands,
    async close() {
      rl.close();
      child.stdin.end();
      await new Promise((resolve) => {
        const timer = setTimeout(() => {
          child.kill('SIGKILL');
          resolve();
        }, 1000);
        child.once('exit', () => {
          clearTimeout(timer);
          resolve();
        });
      });
    },
  };
}
