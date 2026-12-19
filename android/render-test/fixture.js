(function () {
  var now = Math.floor(Date.now()/1000);
  Ven4Panel.setLayout({
    version: 1, orientation: 'landscape', grid: {cols: 8, rows: 4}, language: 'ru',
    screens: [{id: 's1', name: 'Проверка', blocks: [
      {id:'a', type:'servers', x:0, y:0, w:4, h:4, opts:{}},
      {id:'b', type:'alerts', x:4, y:0, w:4, h:2, opts:{}},
      {id:'c', type:'notify', x:4, y:2, w:4, h:2, opts:{}}
    ]}], alerts: {enabled:true, flash:false, sound:false}
  });
  Ven4Panel.setState({
    time: now, errors: {},
    servers: [{id:'s', name:'Сайт', status:'down'}, {id:'m',name:'Мониторинг',status:'ok',ping:12,
      m:{cpu:15,ramPct:12,ramTotal:4294967296,diskPct:25,diskTotal:17179869184,load:[0.7],cores:4,uptime:480}}],
    alerts:{items:[{id:'a',kind:'server',name:'Сайт',level:'bad',since:now-120,acked:true},
      {id:'b',kind:'temp',target:'gpu',value:88,level:'warn',since:now-300,acked:true}]},
    notify:{access:'allowed',items:[{id:'1', app:'app', appName:'Почта', count:1, time:now,
      title:'Новый отчёт № 7',text:'Пыть-Ях · Ёжик — 25 °C'}]}
  });
}());
