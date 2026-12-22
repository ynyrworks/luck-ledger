// 用法：node gen-svg.cjs <輸出資料夾>（輸出本資料夾的 SVG 原稿）
// 產生三個方向的圖示 SVG（完整版 256 與小尺寸簡化版 24）
const fs=require("fs");const out=process.argv[2];
const NAVY="#26304a",RIM="#4d5d88",PAPER="#f3eee2",SPINE="#d3c9b3",LINE="#b8ae98",GOLD="#f2ad3d",GOLD2="#ffd27a",PURPLE="#a889ee",BLUE="#5f9fe8";
const f=n=>+n.toFixed(2);
const pt=(cx,cy,r,deg)=>[f(cx+r*Math.cos(deg*Math.PI/180)),f(cy-r*Math.sin(deg*Math.PI/180))];
const arc=(cx,cy,r,a0,a1)=>{const p0=pt(cx,cy,r,a0),p1=pt(cx,cy,r,a1);return `M${p0} A${r} ${r} 0 0 1 ${p1}`.replace(/,/g," ")};
const star4=(cx,cy,R,k=0.12)=>{const r=R*k;return `M${cx} ${cy-R} Q${f(cx+r)} ${f(cy-r)} ${cx+R} ${cy} Q${f(cx+r)} ${f(cy+r)} ${cx} ${cy+R} Q${f(cx-r)} ${f(cy+r)} ${cx-R} ${cy} Q${f(cx-r)} ${f(cy-r)} ${cx} ${cy-R}Z`};
const svg=(vb,body)=>`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${vb} ${vb}">\n${body}\n</svg>\n`;
const tile=(vb)=>vb===256?`<rect x="10" y="10" width="236" height="236" rx="54" fill="${NAVY}" stroke="${RIM}" stroke-width="6"/>`:`<rect x="0.75" y="0.75" width="22.5" height="22.5" rx="5.25" fill="${NAVY}" stroke="${RIM}" stroke-width="1"/>`;
const files={};
// A：手帳＋運氣指針（藍→紫→金）
{const cx=146,cy=158,r=40;
files["a-gauge.svg"]=svg(256,[tile(256),
`<rect x="58" y="38" width="40" height="182" rx="18" fill="${SPINE}"/>`,
`<path d="M84 38H184a18 18 0 0 1 18 18V202a18 18 0 0 1-18 18H84Z" fill="${PAPER}"/>`,
`<path d="M108 74H170" stroke="${LINE}" stroke-width="8" stroke-linecap="round"/>`,
`<path d="${arc(cx,cy,r,180,122)}" stroke="${BLUE}" stroke-width="18" fill="none"/>`,
`<path d="${arc(cx,cy,r,118,62)}" stroke="${PURPLE}" stroke-width="18" fill="none"/>`,
`<path d="${arc(cx,cy,r,58,0)}" stroke="${GOLD}" stroke-width="18" fill="none"/>`,
`<path d="M${cx} ${cy}L${pt(cx,cy,33,38).join(" ")}" stroke="${NAVY}" stroke-width="10" stroke-linecap="round"/>`,
`<circle cx="${cx}" cy="${cy}" r="12" fill="${NAVY}"/>`,
`<path d="M108 196H176" stroke="${LINE}" stroke-width="8" stroke-linecap="round"/>`].join("\n"));
const c2=[13.2,15.6],r2=4.6;
files["a-gauge-small.svg"]=svg(24,[tile(24),
`<rect x="4.5" y="3" width="5" height="18" rx="1.8" fill="${SPINE}"/>`,
`<path d="M7.5 3H17.7a1.8 1.8 0 0 1 1.8 1.8V19.2a1.8 1.8 0 0 1-1.8 1.8H7.5Z" fill="${PAPER}"/>`,
`<path d="${arc(c2[0],c2[1],r2,180,92)}" stroke="${BLUE}" stroke-width="2.8" fill="none"/>`,
`<path d="${arc(c2[0],c2[1],r2,88,0)}" stroke="${GOLD}" stroke-width="2.8" fill="none"/>`,
`<path d="M${c2[0]} ${c2[1]}L${pt(c2[0],c2[1],3.9,40).join(" ")}" stroke="${NAVY}" stroke-width="1.8" stroke-linecap="round"/>`,
`<circle cx="${c2[0]}" cy="${c2[1]}" r="1.5" fill="${NAVY}"/>`].join("\n"));}
// B：翻開的手帳跳出金色星光
files["b-sparkle.svg"]=svg(256,[tile(256),
`<path d="M128 210C106 198 80 194 42 199V116C80 110 106 114 128 128C150 114 176 110 214 116V199C176 194 150 198 128 210Z" fill="${SPINE}"/>`,
`<path d="M128 200C106 188 82 184 48 189V110C82 104 106 108 128 122Z" fill="${PAPER}"/>`,
`<path d="M128 200C150 188 174 184 208 189V110C174 104 150 108 128 122Z" fill="${PAPER}"/>`,
`<path d="M72 138C90 134 104 136 114 142M72 160C90 156 104 158 114 164M184 138C166 134 152 136 142 142M184 160C166 156 152 158 142 164" stroke="${LINE}" stroke-width="6" stroke-linecap="round" fill="none"/>`,
`<path d="${star4(128,74,52)}" fill="${GOLD}"/>`,
`<path d="${star4(76,48,15,0.18)}" fill="${GOLD2}"/>`,
`<path d="${star4(182,44,11,0.18)}" fill="${GOLD2}"/>`,
`<path d="M170 186V226L180 216L190 226V183Z" fill="#e2675f"/>`].join("\n"));
files["b-sparkle-small.svg"]=svg(24,[tile(24),
`<path d="M12 20.6C10 19.6 7.6 19.2 3.6 19.6V12.6C7.6 12 10 12.4 12 13.8C14 12.4 16.4 12 20.4 12.6V19.6C16.4 19.2 14 19.6 12 20.6Z" fill="${PAPER}"/>`,
`<path d="M12 13.8V20.6" stroke="${SPINE}" stroke-width="1.2"/>`,
`<path d="${star4(12,7.6,6.2,0.16)}" fill="${GOLD}"/>`].join("\n"));
// C：書籤＋抽卡光芒
{const c=[128,104];const rays=[[200,PURPLE],[160,GOLD],[20,GOLD],[-20,PURPLE],[235,BLUE],[-55,BLUE]];
const wedge=(cx,cy,R,a,h)=>{const p1=pt(cx,cy,R,a-h),p2=pt(cx,cy,R,a+h);return `M${cx} ${cy}L${p1.join(" ")}L${p2.join(" ")}Z`};
files["c-bookmark.svg"]=svg(256,[`<defs><clipPath id="t"><rect x="10" y="10" width="236" height="236" rx="54"/></clipPath></defs>`,tile(256),
`<g clip-path="url(#t)" opacity="0.55">${rays.map(([a,col])=>`<path d="${wedge(c[0],c[1],190,a,8)}" fill="${col}"/>`).join("")}</g>`,
`<path d="M98 30H158V218L128 190L98 218Z" fill="${GOLD}" stroke="${NAVY}" stroke-width="6" stroke-linejoin="round"/>`,
`<path d="${star4(128,100,26,0.16)}" fill="${NAVY}"/>`].join("\n"));
files["c-bookmark-small.svg"]=svg(24,[tile(24),
`<path d="M3.5 7.5L8 9.6M3.5 15L8 13.6M20.5 7.5L16 9.6M20.5 15L16 13.6" stroke="${PURPLE}" stroke-width="1.6" stroke-linecap="round"/>`,
`<path d="M8.6 2.6H15.4V21.2L12 18.4L8.6 21.2Z" fill="${GOLD}"/>`,
`<path d="${star4(12,9,3.4,0.18)}" fill="${NAVY}"/>`].join("\n"));}
for(const [k,v] of Object.entries(files))fs.writeFileSync(out+"/"+k,v);
console.log(Object.keys(files).join(" "));
// B 中尺寸（32/40/48）：去掉頁面線條與小星，線條加粗
const files2={};
files2["b-sparkle-mid.svg"]=svg(256,[tile(256),
`<path d="M128 216C104 202 76 198 34 203V112C76 106 104 110 128 126C152 110 180 106 222 112V203C180 198 152 202 128 216Z" fill="${SPINE}"/>`,
`<path d="M128 204C104 190 78 186 42 191V104C78 98 104 102 128 118Z" fill="${PAPER}"/>`,
`<path d="M128 204C152 190 178 186 214 191V104C178 98 152 102 128 118Z" fill="${PAPER}"/>`,
`<path d="${star4(128,70,56,0.15)}" fill="${GOLD}"/>`].join("\n"));
for(const [k,v] of Object.entries(files2))fs.writeFileSync(out+"/"+k,v);
