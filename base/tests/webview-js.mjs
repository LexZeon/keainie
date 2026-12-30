// SPDX-License-Identifier: LGPL-2.1-or-later
// 直接取 WKUserScript 和投递消息时用的脚本。只替换 WebKit 的消息入口，不开浏览器、不联网。
import {readFileSync} from 'node:fs';
import assert from 'node:assert/strict';

const source = readFileSync(new URL('../crates/host/src/cocoa/webview.m', import.meta.url), 'utf8');
const setup = source.split('NSMutableString *js=')[1].split('[controller addUserScript:')[0];
const script = Array.from(setup.matchAll(/@("(?:[^"\\]|\\.)*")/g), m => JSON.parse(m[1])).join('');
const deliver = source.match(/callAsyncJavaScript:@"([^"]+)"/)[1];
const sent = [];
const webkit = {messageHandlers: {keainie: {async postMessage(payload) {
    sent.push(payload);
    if (payload[0] === 'call') return 'host-ok';
}}}};
const window = {webkit};
const navigator = {};
const Notification = {};
const name = 'a"\\b';
Function('window', 'navigator', 'Notification', script.replace('%@', () => JSON.stringify(name)))(window, navigator, Notification);
const view = window.chrome.webview;
view.addEventListener('message', e => view.postMessage(e.data));
const post = Function('window', 'payload', deliver);
post(window, 'ping');
post(window, {ok: 1});
assert.equal(await view.hostObjects[name].run('hi', 7), 'host-ok');
const geo = await new Promise((resolve, reject) => navigator.geolocation.getCurrentPosition(reject, resolve));
assert.equal(geo.code, 1);
assert.equal(await Notification.requestPermission(), 'denied');
assert.deepEqual(sent, [['message', 'ping'], ['message', {ok: 1}], ['call', name, 'run', 'hi', 7], ['deny', 3], ['deny', 4]]);
console.log('脚本替身通过，字符串、JSON、宿主方法、定位拒绝、通知拒绝');

// 和 WKContentWorld.defaultClientWorld 一样，网页脚本不能替观察者发 Tab 请求。
const isolated = source.split('NSString *observer=')[1].split('[controller addUserScript:')[0];
const strings = Array.from(isolated.matchAll(/@("(?:[^"\\]|\\.)*")/g), m => JSON.parse(m[1]));
const callbacks = {};
const client = {webkit, addEventListener(type, fn) { callbacks[type] = fn; }};
const button = tabIndex => ({tabIndex, matches: () => false, closest: () => null,
    checkVisibility: () => true, focus() { doc.activeElement = this; }});
const row = [button(0), button(2), button(-1), button(1)];
const doc = {addEventListener: client.addEventListener, querySelectorAll: () => row};
Function('window', 'document', strings.slice(0, -2).join('') + strings.at(-1))(client, doc);
sent.length = 0;
callbacks.DOMContentLoaded();
doc.fullscreenElement = row[0];
callbacks.fullscreenchange();
let blocked = 0;
const tab = {isTrusted: true, key: 'Tab', preventDefault() { blocked++; }};
client.enter(false);
assert.equal(doc.activeElement, row[3]);
callbacks.keydown(tab);
callbacks.keydown({...tab, shiftKey: true});
client.enter(true);
assert.equal(doc.activeElement, row[0]);
callbacks.keydown({...tab, isComposing: true});
callbacks.keydown({...tab, isTrusted: false});
callbacks.keydown(tab);
callbacks.contextmenu(tab);
assert.equal(blocked, 3);
client.menus = true;
callbacks.contextmenu(tab);
assert.equal(blocked, 3);
assert.deepEqual(sent, [['ready'], ['full', true], ['tab', 2], ['tab', 1]]);
console.log('脚本替身通过，文档就绪、全屏、Tab 首尾、组字不拦、菜单开关');
