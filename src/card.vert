#version 300 es
precision highp float;
uniform vec2 screen;
uniform vec4 rect;
uniform vec4 pose;
out vec2 uv;
void main(){
 vec2 a=vec2(float(gl_VertexID & 1),float(gl_VertexID >> 1));
 vec2 p=(a-.5)*(rect.zw+2.*pose.z);
 uv=.5+p/rect.zw;
 // QQuickItem applies in-plane rotation before the custom Y transform.
 float c=cos(pose.x),s=sin(pose.x);
 p=mat2(c,s,-s,c)*p;
 float w=1.+p.x*sin(pose.y)/1024.;
 p.x*=cos(pose.y);
 vec2 xy=(rect.xy-screen*.5)*w+p;
 gl_Position=vec4(xy*vec2(2.,-2.)/screen,0.,w);
}
