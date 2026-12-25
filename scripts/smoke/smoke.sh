#!/usr/bin/env bash
# Smoke test on an emulator (which has no NFC chip): the no-NFC screen, then tag reads and
# writes fed through the same code the native NFC events use, records, saving, history.
PKG=com.anuragstpl.tagsmith
source "$(dirname "$0")/${SMOKE_HEAD:-head.sh}"
shot 01-no-nfc
connect
W='const w=ms=>new Promise(r=>setTimeout(r,ms));'
js "JSON.stringify({banner: getComputedStyle(document.documentElement).getPropertyValue('--banner'), top: getComputedStyle(document.documentElement).getPropertyValue('--top'), read: document.getElementById('read-body').innerText.slice(0,80)})"
js "(async()=>{$W __tag.pretendNfc(); await w(500); const n = await __tag.read([{kind:'url',url:'https://cafe-sora.example/menu'},{kind:'wifi',ssid:'Sora Guest',password:'coffee123',auth:'wpa'},{kind:'contact',name:'Priya Nair',phone:'+65 8123 4567',email:'priya@example.com',org:'Sora',url:''}]); await w(800); return n + ' records | ' + document.getElementById('read-body').innerText.replace(/\n/g,' | ').slice(0,300)})()"
shot 02-tag-read
js "(async()=>{$W document.querySelector('[data-tab=write]').click(); await w(500); const i=document.getElementById('f-url'); i.value='example.com/hello'; i.dispatchEvent(new Event('input',{bubbles:true})); await w(800); return document.getElementById('w-size').innerText})()"
shot 03-write
js "(async()=>{$W document.getElementById('w-go').click(); await w(900); const t=document.getElementById('hold-title').innerText; __tag.written(true); await w(500); return t + ' -> ' + document.getElementById('hold-title').innerText + ' / ' + document.getElementById('hold-text').innerText})()"
shot 04-written
sleep 2
js "(async()=>{$W document.querySelector('[data-kind=wifi]').click(); await w(400); const s=document.getElementById('f-ssid'); s.value='Cafe'; s.dispatchEvent(new Event('input',{bubbles:true})); const p=document.getElementById('f-password'); p.value='short'; p.dispatchEvent(new Event('input',{bubbles:true})); document.getElementById('w-go').click(); await w(600); return document.getElementById('toast').innerText})()"
js "(async()=>{$W const p=document.getElementById('f-password'); p.value='longenough1'; p.dispatchEvent(new Event('input',{bubbles:true})); document.getElementById('w-save').click(); await w(600); document.getElementById('s-yes').click(); await w(800); document.querySelector('[data-tab=saved]').click(); await w(500); return document.getElementById('saved-body').innerText.replace(/\n/g,' | ')})()"
shot 05-saved
js "(async()=>{$W document.querySelector('[data-saved]').click(); await w(600); return document.getElementById('sheet').innerText.replace(/\n/g,' | ').slice(0,200)})()"
shot 06-saved-sheet
js "(async()=>{$W document.getElementById('scrim').click(); document.querySelector('[data-tab=write]').click(); await w(300); document.getElementById('sw-lock').click(); await w(500); return document.getElementById('sheet').innerText.replace(/\n/g,' | ')})()"
shot 07-lock-warning
js "(async()=>{$W document.getElementById('c-no').click(); await w(300); await __tag.read([], 'NTAG213'); await w(500); document.querySelector('[data-tab=history]').click(); await w(500); return document.getElementById('history-body').innerText.replace(/\n/g,' | ')})()"
shot 08-history
adb shell am force-stop "$PKG"; sleep 1
adb shell am start -W -n "$PKG/.MainActivity"; sleep 10
connect
js "(async()=>{await new Promise(r=>setTimeout(r,1000)); const s=__tag.store(); return 'history=' + s.history.length + ' saved=' + s.saved.length})()"
shot 09-reopened
finish
