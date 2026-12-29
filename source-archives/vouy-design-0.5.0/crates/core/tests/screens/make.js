// Draws the HTML screens of the set with Chromium and writes each picture and its words.
// NODE_PATH=$(npm root -g) node make.js
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');

const font = fs.readFileSync(path.join(__dirname, '../../../../vendor/desigma/fonts/assets/inter/Inter[opsz,wght].ttf')).toString('base64');
const css = `@font-face{font-family:I;src:url(data:font/ttf;base64,${font})}
*{box-sizing:border-box;margin:0;padding:0}body{font:400 14px/20px I;color:#18181b;background:#f4f4f5;overflow:hidden;position:relative}
div{position:relative}.a{position:absolute}.row{display:flex;align-items:center;gap:12px}.col{display:flex;flex-direction:column;gap:12px}
.between{justify-content:space-between}.card{background:#fff;border-radius:14px;border:1px solid #e4e4e7;padding:18px}
.raised{box-shadow:0 1px 2px rgba(0,0,0,.08),0 8px 24px rgba(0,0,0,.10)}.btn{background:#2563eb;color:#fff;border-radius:9px;padding:9px 18px;font-weight:600;display:inline-block}
.ghost{border:1px solid #d4d4d8;border-radius:9px;padding:8px 16px;background:#fff;font-weight:500;display:inline-block}
.dim{color:#71717a}.h1{font-size:28px;line-height:36px;font-weight:700}.h2{font-size:18px;line-height:26px;font-weight:600}.big{font-size:34px;line-height:42px;font-weight:700}
.dot{width:40px;height:40px;border-radius:20px;flex:none}.chip{border-radius:99px;padding:2px 10px;font-size:12px;font-weight:600;background:#dcfce7;color:#166534}
.field{height:42px;border:1px solid #d4d4d8;border-radius:9px;background:#fff;padding:10px 12px;color:#a1a1aa}`;

const icons = {
  home: '<path d="M3 11l9-8 9 8v10H15v-6H9v6H3z"/>', bell: '<path d="M6 16V10a6 6 0 0112 0v6l2 2H4z"/><path d="M10 21h4"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4 21c0-5 4-7 8-7s8 2 8 7"/>', search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>',
  heart: '<path d="M12 20S3 14 3 8.5A4.5 4.5 0 0112 6a4.500 4.500 0 019 2.500C21 14 12 20 12 20z"/>', star: '<path d="M12 3l2.700 6 6.300.600-4.800 4.300 1.400 6.400L12 17l-5.600 3.300 1.400-6.400L3 9.600 9.300 9z"/>',
  check: '<path d="M4 12l5 5L20 6"/>', plus: '<path d="M12 4v16M4 12h16"/>', menu: '<path d="M4 6h16M4 12h16M4 18h16"/>', mail: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 7l9 6 9-6"/>',
  gear: '<circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="8"/>', play: '<path d="M7 4l13 8-13 8z"/>',
};
const icon = (n, s = 20, c = '#3f3f46') => `<svg width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="${c}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="display:block;flex:none">${icons[n]}</svg>`;
const many = (n, f) => Array.from({ length: n }, (_, i) => f(i)).join('');
const at = (x, y, w, h, style, inside = '', cls = '') => `<div class="a ${cls}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px;${style}">${inside}</div>`;
const pick = (a, i) => a[i % a.length];
const colors = ['#f97316', '#8b5cf6', '#06b6d4', '#ec4899', '#22c55e', '#eab308'];
const side = (items, on) => at(0, 0, 220, 800, 'background:#fff;border-right:1px solid #e4e4e7;padding:20px 14px',
  `<div class="h2" style="padding:0 10px 18px">Northwind</div>` + items.map((t, i) => `<div class="row" style="padding:9px 10px;border-radius:8px;margin-bottom:4px;${i == on ? 'background:#eff6ff;color:#1d4ed8;font-weight:600' : ''}">${icon(pick(['home', 'user', 'mail', 'bell', 'gear', 'star'], i), 18, i == on ? '#1d4ed8' : '#52525b')}<span>${t}</span></div>`).join(''));

const pages = {
  overview: [1200, 800, side(['Overview', 'Customers', 'Messages', 'Alerts', 'Settings'], 0) +
    at(252, 28, 500, 40, '', '<div class="h1">Overview</div>') + at(1040, 28, 130, 38, '', '<span class="btn">New report</span>') +
    many(4, i => at(252 + i * 232, 92, 216, 118, '', `<div class="dim">${pick(['Revenue', 'Orders', 'Visitors', 'Refunds'], i)}</div><div class="h1" style="margin:6px 0">${pick(['$48,210', '1,284', '32,904', '17'], i)}</div><span class="chip">${pick(['+12%', '+4%', '+28%', '-2%'], i)}</span>`, 'card raised')) +
    at(252, 232, 600, 320, '', `<div class="h2">Sales by month</div>` + many(12, i => at(24 + i * 47, 290 - (60 + (i * 53) % 170), 28, 60 + (i * 53) % 170, 'background:linear-gradient(180deg,#60a5fa,#2563eb);border-radius:6px 6px 0 0')), 'card') +
    at(868, 232, 304, 320, '', `<div class="h2" style="margin-bottom:12px">Top customers</div>` + many(5, i => `<div class="row" style="margin-bottom:12px"><div class="dot" style="background:${pick(colors, i)};width:34px;height:34px"></div><div><div style="font-weight:600">${pick(['Ada Jones', 'Bo Chen', 'Cleo Park', 'Dan Ruiz', 'Eli Novak'], i)}</div><div class="dim">${pick(['$9,120', '$7,400', '$6,030', '$4,870', '$3,210'], i)}</div></div></div>`), 'card') +
    at(252, 572, 920, 200, '', `<div class="h2" style="margin-bottom:10px">Recent orders</div>` + many(4, i => `<div class="row between" style="border-bottom:1px solid #f4f4f5;padding:8px 0"><span>${pick(['Order 1042', 'Order 1041', 'Order 1040', 'Order 1039'], i)}</span><span class="dim">${pick(['Desk lamp', 'Wool chair', 'Oak shelf', 'Tea set'], i)}</span><span>${pick(['$84', '$220', '$145', '$38'], i)}</span></div>`), 'card')],
  signin: [390, 720, at(0, 0, 390, 720, 'background:linear-gradient(180deg,#eef2ff,#ffffff)') + at(163, 90, 64, 64, 'border-radius:18px;background:linear-gradient(135deg,#6366f1,#ec4899);box-shadow:0 10px 24px rgba(99,102,241,.35)') +
    at(0, 180, 390, 40, 'text-align:center', '<div class="h1">Welcome back</div>') + at(0, 222, 390, 22, 'text-align:center', '<div class="dim">Sign in to continue</div>') +
    at(32, 280, 326, 20, '', '<div style="font-weight:600">Email</div>') + at(32, 306, 326, 42, '', 'ada@example.com', 'field') +
    at(32, 368, 326, 20, '', '<div style="font-weight:600">Password</div>') + at(32, 394, 326, 42, '', 'Your password', 'field') +
    at(32, 466, 326, 46, 'background:#4f46e5;border-radius:12px;color:#fff;font-weight:600;text-align:center;padding-top:13px;box-shadow:0 2px 4px rgba(0,0,0,.1),0 12px 28px rgba(79,70,229,.3)', 'Sign in') +
    at(32, 532, 326, 44, 'border:1px solid #d4d4d8;border-radius:12px;background:#fff;text-align:center;padding-top:11px;font-weight:500', 'Continue with a passkey') +
    at(0, 660, 390, 20, 'text-align:center;color:#4f46e5;font-weight:600', 'Create an account')],
  pricing: [1200, 720, at(0, 40, 1200, 40, 'text-align:center', '<div class="big">Simple pricing</div>') + at(0, 90, 1200, 24, 'text-align:center', '<div class="dim">Change or cancel at any time</div>') +
    many(3, i => at(120 + i * 330, 150, 300, 500, i == 1 ? 'background:#111827;color:#fff;border-color:#111827' : '', `<div class="h2">${pick(['Starter', 'Team', 'Company'], i)}</div><div class="big" style="margin:14px 0">${pick(['$0', '$12', '$49'], i)}</div><div style="opacity:.6;margin-bottom:20px">per person each month</div>` + many(5, k => `<div class="row" style="margin-bottom:14px">${icon('check', 18, i == 1 ? '#4ade80' : '#16a34a')}<span>${pick(['Unlimited files', 'Shared libraries', 'Version history', 'Priority help', 'Single sign on'], k)}</span></div>`) + `<div style="margin-top:24px;text-align:center" class="btn">Choose plan</div>`, 'card raised'))],
  profile: [390, 780, at(0, 0, 390, 200, 'background:linear-gradient(135deg,#0ea5e9,#6366f1)') + at(147, 140, 96, 96, 'border-radius:48px;background:#fbbf24;border:4px solid #fff;box-shadow:0 6px 18px rgba(0,0,0,.18)') +
    at(0, 250, 390, 32, 'text-align:center', '<div class="h2" style="font-size:22px">Mira Holm</div>') + at(0, 282, 390, 22, 'text-align:center', '<div class="dim">Product designer in Oslo</div>') +
    many(3, i => at(24 + i * 118, 326, 106, 76, 'text-align:center;padding:14px', `<div class="h2">${pick(['128', '4.2k', '310'], i)}</div><div class="dim">${pick(['Posts', 'Followers', 'Following'], i)}</div>`, 'card')) +
    at(24, 426, 165, 42, 'text-align:center', '<span class="btn" style="width:100%">Follow</span>') + at(201, 426, 165, 42, 'text-align:center', '<span class="ghost" style="width:100%">Message</span>') +
    many(6, i => at(24 + (i % 3) * 116, 496 + Math.floor(i / 3) * 116, 108, 108, `border-radius:12px;background:linear-gradient(${45 * i}deg,${pick(colors, i)},${pick(colors, i + 2)})`)) +
    at(0, 724, 390, 56, 'background:#fff;border-top:1px solid #e4e4e7;display:flex;justify-content:space-around;align-items:center', ['home', 'search', 'heart', 'user'].map(n => icon(n, 24)).join(''))],
  inbox: [1200, 760, side(['Inbox', 'Starred', 'Sent', 'Drafts', 'Settings'], 0) + at(220, 0, 380, 760, 'background:#fff;border-right:1px solid #e4e4e7',
    many(8, i => `<div style="padding:14px 18px;border-bottom:1px solid #f4f4f5;height:94px;${i == 1 ? 'background:#eff6ff' : ''}"><div class="row between"><b>${pick(['Ada Jones', 'Bo Chen', 'Cleo Park', 'Dan Ruiz'], i)}</b><span class="dim">${pick(['09:41', '08:12', 'Monday', 'Sunday'], i)}</span></div><div>${pick(['The new floor plan', 'Invoice for March', 'Lunch on Friday?', 'Notes from the call'], i)}</div><div class="dim">${pick(['Here is the drawing we spoke', 'Thank you, payment is due', 'There is a new place nearby', 'Three things to follow up on'], i)}</div></div>`)) +
    at(640, 30, 520, 40, '', '<div class="h1">Invoice for March</div>') + at(640, 90, 520, 40, '', `<div class="row"><div class="dot" style="background:#8b5cf6"></div><div><b>Bo Chen</b><div class="dim">bo@example.com</div></div></div>`) +
    at(640, 160, 520, 300, '', `<div style="line-height:26px">Hello,<br>Thank you for the work in March.<br>The invoice is attached below.<br>Payment is due in 14 days.<br><br>Best wishes,<br>Bo</div>`) +
    at(640, 470, 300, 70, '', `<div class="row">${icon('mail', 28, '#2563eb')}<div><b>invoice-march.pdf</b><div class="dim">84 KB</div></div></div>`, 'card') + at(640, 580, 100, 40, '', '<span class="btn">Reply</span>') + at(748, 580, 110, 40, '', '<span class="ghost">Forward</span>')],
  player: [390, 760, at(0, 0, 390, 760, 'background:linear-gradient(180deg,#312e81,#0f0f1a)') + at(24, 30, 24, 24, '', icon('menu', 24, '#fff')) + at(0, 32, 390, 20, 'text-align:center;color:#fff;font-weight:600', 'Now playing') +
    at(45, 90, 300, 300, 'border-radius:24px;background:radial-gradient(circle at 30% 30%,#f472b6,#7c3aed 60%,#1e1b4b);box-shadow:0 8px 16px rgba(0,0,0,.3),0 30px 60px rgba(0,0,0,.45)') +
    at(32, 420, 326, 30, 'color:#fff', '<div class="h2" style="font-size:22px">Night drive</div>') + at(32, 452, 326, 20, 'color:#a5b4fc', 'The Quiet Lights') +
    at(32, 500, 326, 6, 'background:#4b4b7a;border-radius:3px') + at(32, 500, 140, 6, 'background:#fff;border-radius:3px') + at(164, 495, 16, 16, 'background:#fff;border-radius:8px') +
    at(32, 516, 50, 20, 'color:#c7d2fe;font-size:12px', '1:24') + at(328, 516, 30, 20, 'color:#c7d2fe;font-size:12px', '3:52') +
    at(159, 560, 72, 72, 'border-radius:36px;background:#fff;display:flex;align-items:center;justify-content:center;box-shadow:0 10px 30px rgba(255,255,255,.2)', icon('play', 30, '#312e81')) +
    at(70, 582, 28, 28, '', icon('heart', 28, '#fff')) + at(292, 582, 28, 28, '', icon('star', 28, '#fff')) +
    at(24, 670, 342, 64, 'background:#1f1d3d;border-radius:16px;padding:12px 16px;color:#fff', `<div class="row between"><div><b>Up next</b><div style="color:#a5b4fc">Harbour lights</div></div>${icon('plus', 22, '#fff')}</div>`)],
  checkout: [1100, 760, at(60, 40, 400, 36, '', '<div class="h1">Checkout</div>') + at(60, 100, 600, 280, '', `<div class="h2" style="margin-bottom:14px">Delivery</div>`, 'card') +
    ['Name', 'Street', 'City', 'Postal code'].map((t, i) => at(80 + (i % 2) * 284, 160 + Math.floor(i / 2) * 86, 270, 70, '', `<div style="font-weight:600;margin-bottom:6px">${t}</div><div class="field">${pick(['Ada Jones', '12 Harbour Road', 'Bergen', '5003'], i)}</div>`)).join('') +
    at(60, 400, 600, 300, '', `<div class="h2" style="margin-bottom:14px">Payment</div>` + many(3, i => `<div class="row" style="border:${i == 0 ? '2px solid #2563eb' : '1px solid #e4e4e7'};border-radius:12px;padding:16px;margin-bottom:12px"><div style="width:18px;height:18px;border-radius:9px;border:${i == 0 ? '5px solid #2563eb' : '2px solid #a1a1aa'}"></div><span>${pick(['Card', 'Bank transfer', 'Invoice'], i)}</span></div>`), 'card') +
    at(700, 100, 340, 420, '', `<div class="h2" style="margin-bottom:14px">Your order</div>` + many(3, i => `<div class="row" style="margin-bottom:14px"><div style="width:56px;height:56px;border-radius:10px;background:linear-gradient(135deg,${pick(colors, i)},${pick(colors, i + 3)})"></div><div style="flex:1"><b>${pick(['Desk lamp', 'Tea set', 'Oak shelf'], i)}</b><div class="dim">1 item</div></div><span>${pick(['$84', '$38', '$145'], i)}</span></div>`) + `<div class="row between" style="border-top:1px solid #e4e4e7;padding-top:14px"><b>Total</b><b>$267</b></div><div class="btn" style="width:100%;text-align:center;margin-top:20px">Pay now</div>`, 'card raised')],
  calendar: [1200, 780, at(32, 24, 400, 36, '', '<div class="h1">March</div>') + at(1050, 24, 120, 38, '', '<span class="btn">New event</span>') +
    ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].map((d, i) => at(32 + i * 163, 80, 150, 20, '', `<div class="dim">${d}</div>`)).join('') +
    many(35, i => at(32 + (i % 7) * 163, 108 + Math.floor(i / 7) * 132, 163, 132, 'border:1px solid #e4e4e7;background:#fff;padding:8px', `<div style="font-weight:600">${i % 31 + 1}</div>` + (i % 4 == 1 ? `<div style="margin-top:6px;background:#dbeafe;color:#1e40af;border-radius:6px;padding:3px 8px;font-size:12px">Design review</div>` : '') + (i % 5 == 2 ? `<div style="margin-top:6px;background:#fce7f3;color:#9d174d;border-radius:6px;padding:3px 8px;font-size:12px">Lunch</div>` : '')))],
  bank: [390, 780, at(24, 30, 300, 24, '', '<div class="dim">Good morning, Ada</div>') + at(330, 26, 36, 36, 'border-radius:18px;background:#f97316') +
    at(24, 80, 342, 190, 'border-radius:22px;background:linear-gradient(135deg,#111827,#374151);color:#fff;padding:22px;box-shadow:0 4px 8px rgba(0,0,0,.15),0 18px 40px rgba(17,24,39,.3)', '<div style="opacity:.7">Balance</div><div class="big">$12,480.20</div><div style="margin-top:50px;opacity:.7">Card ending 4021</div>') +
    ['Send', 'Request', 'Top up', 'More'].map((t, i) => at(24 + i * 90, 294, 72, 80, 'text-align:center', `<div style="width:56px;height:56px;border-radius:28px;background:#fff;margin:0 auto 6px;display:flex;align-items:center;justify-content:center;box-shadow:0 4px 12px rgba(0,0,0,.08)">${icon(pick(['mail', 'bell', 'plus', 'menu'], i), 22, '#111827')}</div><div style="font-size:12px">${t}</div>`)).join('') +
    at(24, 400, 342, 24, '', '<div class="h2">Activity</div>') + many(5, i => at(24, 438 + i * 66, 342, 58, 'background:#fff;border-radius:14px;padding:9px 14px', `<div class="row"><div class="dot" style="background:${pick(colors, i)}"></div><div style="flex:1"><b>${pick(['Corner Market', 'City Transit', 'Book House', 'Cafe Nord', 'Gym'], i)}</b><div class="dim">${pick(['Today', 'Today', 'Yesterday', 'Monday', 'Sunday'], i)}</div></div><b>${pick(['-$24.10', '-$3.50', '-$18.00', '-$6.40', '-$39.00'], i)}</b></div>`))],
  weather: [390, 700, at(0, 0, 390, 700, 'background:linear-gradient(180deg,#38bdf8,#e0f2fe)') + at(0, 50, 390, 30, 'text-align:center;color:#fff', '<div class="h2">Bergen</div>') +
    at(135, 100, 120, 120, 'border-radius:60px;background:radial-gradient(circle,#fde047,#f59e0b);box-shadow:0 0 40px rgba(253,224,71,.8)') + at(0, 240, 390, 80, 'text-align:center;color:#fff;font-size:72px;line-height:80px;font-weight:300', '14°') +
    at(0, 324, 390, 24, 'text-align:center;color:#fff', 'Mostly sunny') + at(20, 380, 350, 120, 'background:rgba(255,255,255,.55);border-radius:20px;display:flex;justify-content:space-around;padding-top:18px', ['Now', '13:00', '14:00', '15:00', '16:00'].map((t, i) => `<div style="text-align:center"><div style="font-size:12px">${t}</div><div style="width:24px;height:24px;border-radius:12px;background:#fbbf24;margin:10px auto"></div><b>${14 + i % 3}°</b></div>`).join('')) +
    at(20, 520, 350, 160, 'background:#fff;border-radius:20px;padding:10px 18px;box-shadow:0 8px 30px rgba(14,116,144,.18)', many(4, i => `<div class="row between" style="padding:7px 0;border-bottom:1px solid #f1f5f9"><span>${pick(['Tomorrow', 'Wednesday', 'Thursday', 'Friday'], i)}</span><span class="dim">${pick(['Rain', 'Cloudy', 'Sunny', 'Sunny'], i)}</span><b>${pick(['11°', '12°', '16°', '15°'], i)}</b></div>`))],
  chat: [390, 740, at(0, 0, 390, 72, 'background:#fff;border-bottom:1px solid #e4e4e7;padding:16px', `<div class="row"><div class="dot" style="background:#06b6d4"></div><div><b>Cleo Park</b><div class="dim">Active now</div></div></div>`) +
    [['Are we still on for Friday?', 0], ['Yes, at noon.', 1], ['The new place by the harbour?', 0], ['That one. I booked a table.', 1], ['Great, see you there!', 0]].map((m, i) => at(m[1] ? 110 : 16, 100 + i * 66, 264, 46, `text-align:${m[1] ? 'right' : 'left'}`, `<span style="display:inline-block;padding:12px 16px;border-radius:18px;${m[1] ? 'background:#2563eb;color:#fff' : 'background:#fff;border:1px solid #e4e4e7'}">${m[0]}</span>`)).join('') +
    at(0, 668, 390, 72, 'background:#fff;border-top:1px solid #e4e4e7') + at(16, 683, 302, 42, '', 'Write a message', 'field') + at(330, 682, 44, 44, 'border-radius:22px;background:#2563eb;display:flex;align-items:center;justify-content:center', icon('play', 18, '#fff'))],
  files: [1200, 700, side(['My files', 'Shared', 'Photos', 'Recent', 'Trash'], 0) + at(252, 26, 300, 36, '', '<div class="h1">My files</div>') + at(860, 24, 310, 42, '', 'Search files', 'field') +
    many(8, i => at(252 + (i % 4) * 232, 92 + Math.floor(i / 4) * 196, 216, 178, '', `<div style="height:96px;border-radius:10px;background:${pick(['#fee2e2', '#dbeafe', '#dcfce7', '#fef9c3'], i)};display:flex;align-items:center;justify-content:center">${icon(pick(['mail', 'star', 'heart', 'home'], i), 36, pick(colors, i))}</div><div style="margin-top:12px;font-weight:600">${pick(['Budget', 'Floor plan', 'Logo', 'Notes', 'Poster', 'Contract', 'Roadmap', 'Photos'], i)}</div><div class="dim">${pick(['2 MB', '8 MB', '120 KB', '14 KB'], i)}</div>`, 'card')) +
    at(252, 500, 920, 170, '', many(3, i => `<div class="row between" style="padding:12px 0;border-bottom:1px solid #f4f4f5"><b style="width:300px">${pick(['meeting.txt', 'budget.csv', 'logo.svg'], i)}</b><span class="dim">${pick(['Today', 'Yesterday', 'Last week'], i)}</span><span class="chip">${pick(['Shared', 'Private', 'Shared'], i)}</span></div>`), 'card')],
  onboarding: [390, 760, at(0, 0, 390, 760, 'background:#fff') + at(45, 80, 300, 300, 'border-radius:150px;background:radial-gradient(circle,#c4b5fd,#ede9fe)') + at(115, 150, 160, 160, 'border-radius:32px;background:linear-gradient(135deg,#8b5cf6,#6d28d9);box-shadow:0 2px 6px rgba(0,0,0,.12),0 12px 24px rgba(109,40,217,.25),0 32px 64px rgba(109,40,217,.2)') +
    at(0, 430, 390, 40, 'text-align:center', '<div class="h1">Plan your week</div>') + at(0, 482, 390, 44, 'text-align:center', '<div class="dim">Put tasks on a calendar<br>and get a nudge in time.</div>') +
    many(3, i => at(171 + i * 18, 566, i == 0 ? 12 : 8, 8, `border-radius:4px;background:${i == 0 ? '#6d28d9' : '#ddd6fe'}`)) + at(32, 620, 326, 50, 'border-radius:14px;background:#6d28d9;color:#fff;font-weight:600;text-align:center;padding-top:15px', 'Get started') + at(0, 692, 390, 20, 'text-align:center', '<span class="dim">I have an account</span>')],
  settings: [800, 760, at(40, 30, 400, 36, '', '<div class="h1">Settings</div>') + many(3, s => at(40, 90 + s * 220, 720, 200, '', `<div class="h2" style="margin-bottom:8px">${pick(['Account', 'Notifications', 'Privacy'], s)}</div>` + many(3, i => `<div class="row between" style="padding:11px 0;border-top:1px solid #f4f4f5"><span>${[['Name', 'Email', 'Language'], ['Email digest', 'Push alerts', 'Mentions'], ['Public profile', 'Show activity', 'Allow invites']][s][i]}</span><div style="width:40px;height:22px;border-radius:11px;background:${(i + s) % 2 ? '#d4d4d8' : '#22c55e'}"><div style="position:absolute;top:2px;left:${(i + s) % 2 ? 2 : 20}px;width:18px;height:18px;border-radius:9px;background:#fff;box-shadow:0 1px 3px rgba(0,0,0,.3)"></div></div></div>`), 'card'))],
  landing: [1200, 800, at(0, 0, 1200, 800, 'background:#fff') + at(80, 28, 200, 26, '', '<div class="h2">Fernway</div>') + ['Product', 'Pricing', 'Docs', 'About'].map((t, i) => at(720 + i * 90, 30, 80, 20, '', `<div style="font-weight:500">${t}</div>`)).join('') + at(1080, 22, 90, 38, '', '<span class="btn">Sign up</span>') +
    at(80, 150, 520, 130, '', '<div style="font-size:52px;line-height:62px;font-weight:800">Plan walks that<br>fit your day</div>') + at(80, 300, 460, 50, '', '<div class="dim" style="font-size:18px;line-height:28px">Routes of any length from your door,<br>with shade, water and quiet streets.</div>') +
    at(80, 390, 150, 46, '', '<span class="btn" style="padding:13px 24px">Try it free</span>') + at(240, 390, 150, 46, '', '<span class="ghost" style="padding:12px 24px">See a route</span>') +
    at(660, 120, 460, 380, 'border-radius:24px;background:linear-gradient(160deg,#bbf7d0,#0d9488);box-shadow:0 20px 50px rgba(13,148,136,.3)', at(60, 80, 340, 220, 'background:#fff;border-radius:16px;padding:20px', '<div class="h2">Morning loop</div><div class="dim">3.4 km, 41 minutes</div>')) +
    many(3, i => at(80 + i * 356, 560, 328, 180, '', `<div style="width:44px;height:44px;border-radius:12px;background:#ccfbf1;display:flex;align-items:center;justify-content:center">${icon(pick(['star', 'heart', 'check'], i), 22, '#0f766e')}</div><div class="h2" style="margin:14px 0 6px">${pick(['Shade first', 'Your pace', 'Offline maps'], i)}</div><div class="dim">${pick(['Streets with trees come first.', 'Times match how you walk.', 'Keep routes on your phone.'], i)}</div>`, 'card raised'))],
};

(async () => {
  const browser = await chromium.launch({ args: ['--font-render-hinting=none', '--disable-lcd-antialiasing'] });
  for (const [name, [w, h, body]] of Object.entries(pages)) {
    const page = await browser.newPage({ viewport: { width: w, height: h }, deviceScaleFactor: 1 });
    await page.setContent(`<!doctype html><style>${css}</style><body style="width:${w}px;height:${h}px">${body}</body>`);
    await page.evaluate(() => document.fonts.ready);
    // What a reader of the picture would give: each line of text and where it is.
    const words = await page.evaluate(() => {
      const out = [];
      const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
      for (let n; (n = walk.nextNode());) {
        const text = n.textContent.trim();
        if (!text) continue;
        const r = document.createRange();
        r.selectNodeContents(n);
        const b = r.getBoundingClientRect();
        out.push({ at: [b.x, b.y, b.width, b.height].map(Math.round), text });
      }
      return out;
    });
    await page.screenshot({ path: path.join(__dirname, name + '.png') });
    fs.writeFileSync(path.join(__dirname, name + '.json'), JSON.stringify(words) + '\n');
    await page.close();
  }
  await browser.close();
})();
