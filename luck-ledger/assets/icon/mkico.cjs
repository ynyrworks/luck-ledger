// 用 PNG 組成 ICO：mkico <out.ico> <png...>（每張 PNG 依自己的尺寸登錄）
const fs=require("fs");const [out,...pngs]=process.argv.slice(2);
const imgs=pngs.map(p=>{const b=fs.readFileSync(p);return {b,w:b.readUInt32BE(16),h:b.readUInt32BE(20)}});
const head=Buffer.alloc(6);head.writeUInt16LE(0,0);head.writeUInt16LE(1,2);head.writeUInt16LE(imgs.length,4);
let off=6+16*imgs.length;const dir=[];
for(const im of imgs){const e=Buffer.alloc(16);e[0]=im.w>=256?0:im.w;e[1]=im.h>=256?0:im.h;e[2]=0;e[3]=0;e.writeUInt16LE(1,4);e.writeUInt16LE(32,6);e.writeUInt32LE(im.b.length,8);e.writeUInt32LE(off,12);off+=im.b.length;dir.push(e)}
fs.writeFileSync(out,Buffer.concat([head,...dir,...imgs.map(i=>i.b)]));console.log(out,imgs.map(i=>i.w).join(","));
