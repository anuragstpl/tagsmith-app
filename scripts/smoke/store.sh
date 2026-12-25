#!/usr/bin/env bash
# Store screenshots (1080x1920). The emulator has no NFC chip, so tag reads and writes are
# fed through the same code the native NFC events use.
PKG=com.anuragstpl.tagsmith
source "$(dirname "$0")/${SMOKE_HEAD:-head.sh}"
source "$(dirname "$0")/${STORE_HEAD:-store-head.sh}"
store_setup
W='const w=ms=>new Promise(r=>setTimeout(r,ms));'
INP='const set=(id,v)=>{const e=document.getElementById(id); e.value=v; e.dispatchEvent(new Event("input",{bubbles:true}));};'
js "(async()=>{$W __tag.pretendNfc(); await w(800); return document.getElementById('read-body').innerText.slice(0,80)})()"
sshot 1-ready 1
js "(async()=>{$W await __tag.read([{kind:'wifi',ssid:'Harbor Guest',password:'sunnyday42',auth:'wpa'},{kind:'url',url:'https://harborcafe.example/menu'},{kind:'contact',name:'Harbor Café',phone:'+1 415 555 0134',email:'hello@harborcafe.example',org:'Harbor Café',url:''}], 'NTAG215'); await w(900); return document.getElementById('read-body').innerText.slice(0,120)})()"
sshot 2-read 1
js "(async()=>{$W $INP document.querySelector('[data-tab=write]').click(); await w(500); document.querySelector('[data-kind=wifi]').click(); await w(400); set('f-ssid','Home 5G'); set('f-password','correct-horse-7'); await w(700); return document.getElementById('w-size').innerText})()"
sshot 3-write-wifi 1
js "(async()=>{$W document.getElementById('w-go').click(); await w(900); return document.getElementById('hold-title').innerText})()"
sshot 4-hold 0.5
js "(async()=>{$W __tag.written(true); await w(500); return document.getElementById('hold-title').innerText})()"
sshot 5-written 0.5
sleep 2
js "(async()=>{$W $INP const save=async(kind,fill)=>{document.querySelector('[data-tab=write]').click(); await w(300); document.querySelector('[data-kind='+kind+']').click(); await w(300); fill(); await w(300); document.getElementById('w-save').click(); await w(600); const y=document.getElementById('s-yes'); if(y){y.click(); await w(700);} }; await save('wifi',()=>{set('f-ssid','Home 5G'); set('f-password','correct-horse-7');}); await save('url',()=>set('f-url','https://harborcafe.example/order')); await save('contact',()=>{set('f-name','Sam Okafor'); set('f-phone','+1 415 555 0182'); set('f-email','sam@okafor.example');}); await save('place',()=>{set('f-lat','37.8080'); set('f-lon','-122.4177'); set('f-label','Pier 39 meeting point');}); await w(2500); document.querySelector('[data-tab=saved]').click(); await w(600); return document.getElementById('saved-body').innerText.replace(/\n/g,' | ').slice(0,300)})()"
sshot 6-saved 1
js "(async()=>{$W await __tag.read([{kind:'url',url:'https://example.com/product/4471'}], 'NTAG213'); await w(400); await __tag.read([{kind:'text',text:'Shelf B3 · Paint brushes'}], 'NTAG216'); await w(400); document.querySelector('[data-tab=history]').click(); await w(600); return document.getElementById('history-body').innerText.replace(/\n/g,' | ').slice(0,300)})()"
sshot 7-history 1
finish
