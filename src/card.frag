#version 300 es
precision highp float;
uniform sampler2D image;
uniform sampler2D label;
uniform vec4 rect;
uniform vec4 pose;
uniform vec4 style;
uniform vec4 tint;
uniform vec4 fan;
in vec2 uv;
out vec4 outColor;
void main(){
 vec2 p=(uv-.5)*rect.zw;
 float r=style.x;
 vec2 q=abs(p)-rect.zw*.5+r;
 float d=length(max(q,0.))+min(max(q.x,q.y),0.)-r;
 float op=pose.w;
 // Solid rounded rectangle, optionally stroked.
 if(style.w==6.){
  float a=op*(1.-smoothstep(-.5,.5,d));
  if(style.y>0.)a*=smoothstep(-style.y-.5,-style.y+.5,d);
  outColor=vec4(tint.rgb*a,a);return;
 }
 float edge=0.,shadowFan=0.;
 if(style.w==3.){
  vec2 v=(uv-fan.xy)*rect.zw;
  float lo=fan.z-fan.w,hi=fan.z+fan.w;
  float left=dot(vec2(sin(lo),cos(lo)),v);
  float right=-dot(vec2(sin(hi),cos(hi)),v);
  float dist=min(left,right);
  if(dist<-.5)discard;
  edge=(1.-smoothstep(0.,1.5,abs(dist)))*smoothstep(8.,40.,length(v));
  shadowFan=.4*(1.-smoothstep(0.,46.,dist))*min(1.,style.y*4.);

 }
 if(style.w==1.){
  vec4 a=texture(image,uv).bgra;
  outColor=a*op;return;
 }
 if(style.w==2.){
  float y=uv.y;
  float a=y<.13?mix(.66,.32,y/.13):y<.24?mix(.32,.06,(y-.13)/.11):y<.5?mix(.06,0.,(y-.24)/.26):y<.78?mix(0.,.18,(y-.5)/.28):mix(.18,.60,(y-.78)/.22);
  outColor=vec4(0.,0.,0.,(1.-(1.-a*style.y)*(1.-style.z))*op);return;
 }
 if(d>1.){
  float sigma=max(1.,pose.z*.30);
  float displaced=d-0.8*sigma*clamp(p.y/(rect.w*.5),-1.,1.);
  float shadow=.55*(1.-.6*style.y)*tint.w*exp(-.5*pow(max(0.,displaced)/sigma,2.))*op;
  outColor=vec4(0.,0.,0.,shadow);return;
 }
 vec2 sz=vec2(textureSize(image,0));
 float ratio=(rect.z/rect.w)/(sz.x/sz.y);
 vec2 coord=.5+(uv-.5)*min(vec2(1.),vec2(ratio,1./ratio));
 if(style.w==4.)coord=mix(vec2(.5)+(uv*vec2(212.,299.8333)-vec2(106.,69.5))/vec2(215.,121.),uv,1.-tint.w);
 vec3 rgb=texture(image,coord).rgb;
 if(style.w==3.)rgb=mix(rgb*(1.-style.y)*(1.-shadowFan),mix(vec3(1.),tint.rgb,.4),edge*tint.w);
 if(style.w==0. || style.w==4.){
  float dress=tint.w;
  if(style.w==0.)rgb*=1.-.66*dress*clamp((uv.y-.55)/.45,0.,1.);
  vec4 text=texture(label,uv).bgra*dress;
  if(style.w==0. && uv.y>.5)text*=.6+.4*fan.x;
  rgb=rgb*(1.-text.a)+text.rgb;
  rgb*=1.-style.y;
  if(style.w==4.&&fan.y>0.)rgb+=.25*exp(-120.*pow(abs(uv.x+.28*uv.y-fan.y),2.));
  float stroke=1.-smoothstep(style.z-.7,style.z+.7,-d);
  rgb=mix(rgb,tint.rgb,stroke*dress*(.18+.77*fan.x));
 }
 float alpha=op*(1.-smoothstep(-.75,.75,d));
 outColor=vec4(rgb*alpha,alpha);
}
