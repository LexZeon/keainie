// SPDX-License-Identifier: MIT
// 同一段画法，几种画的快慢（毫秒）。只到 glFinish，不换到屏幕上，免得量成等屏幕（ADR 0329）。
// x86_64-w64-mingw32-gcc -O2 glspeed.c -o glspeed.exe -lopengl32 -lgdi32
#include <windows.h>
#include <GL/gl.h>
#include <GL/glext.h>
#include <stdio.h>
#include <stdlib.h>
static LARGE_INTEGER hz; static double now(void){ LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart*1e3/hz.QuadPart; }
#define G(type,name) type name=(type)(void*)wglGetProcAddress(#name); if (!name) { puts("缺少 " #name); return 1; }
int main(void){ setvbuf(stdout,0,_IONBF,0); QueryPerformanceFrequency(&hz);
 HWND w=CreateWindowA("static","s",WS_POPUP|WS_VISIBLE,0,0,640,480,0,0,0,0); HDC dc=GetDC(w); PIXELFORMATDESCRIPTOR f={sizeof f,1,PFD_DRAW_TO_WINDOW|PFD_SUPPORT_OPENGL|PFD_DOUBLEBUFFER,0,32}; f.cDepthBits=24; SetPixelFormat(dc,ChoosePixelFormat(dc,&f),&f);
 double t=now(); HGLRC rc=wglCreateContext(dc); if (!rc || !wglMakeCurrent(dc,rc)) return 1;
 double bound=now(); glClear(GL_COLOR_BUFFER_BIT); double clear=now(); glFinish(); double done=now();
 printf("开头一个 %.1f\n",done-t);
 printf("创建绑定 %.3f，首次清屏 %.3f，等完成 %.3f\n",bound-t,clear-bound,done-clear);
 if (!glGetString(GL_VERSION) || glGetError()) return 1;
 t=now(); HGLRC r2=wglCreateContext(dc); if (!r2 || !wglMakeCurrent(dc,r2)) return 1; glClear(GL_COLOR_BUFFER_BIT); glFinish(); printf("再开一个 %.1f\n",now()-t); if (!wglMakeCurrent(dc,rc) || !wglDeleteContext(r2)) return 1;
 printf("版本 %s\n",glGetString(GL_VERSION));
 for(int round=0;round<2;round++){
 t=now(); for(int n=0;n<100;n++){ glClear(GL_COLOR_BUFFER_BIT); for(int i=0;i<2000;i++){ float x=(i%50)/25.f-1,y=(i/50)/20.f-1; glColor3f(x,y,1); glBegin(GL_TRIANGLES); glVertex2f(x,y); glVertex2f(x+.03f,y); glVertex2f(x,y+.03f); glEnd(); } glFinish(); } printf("glBegin 20万次 %.0f\n",now()-t);
 t=now(); for(int n=0;n<100;n++){ glClear(GL_COLOR_BUFFER_BIT); for(int i=0;i<2000;i++){ glPushMatrix(); glTranslatef((i%50)/25.f-1,(i/50)/20.f-1,0); glBegin(GL_TRIANGLES); glVertex2f(0,0); glVertex2f(.03f,0); glVertex2f(0,.03f); glEnd(); glPopMatrix(); } glFinish(); } printf("换矩阵 20万次 %.0f\n",now()-t);
 G(PFNGLGENBUFFERSPROC,glGenBuffers); G(PFNGLBINDBUFFERPROC,glBindBuffer); G(PFNGLBUFFERDATAPROC,glBufferData); G(PFNGLCREATESHADERPROC,glCreateShader); G(PFNGLSHADERSOURCEPROC,glShaderSource); G(PFNGLCOMPILESHADERPROC,glCompileShader); G(PFNGLCREATEPROGRAMPROC,glCreateProgram); G(PFNGLATTACHSHADERPROC,glAttachShader); G(PFNGLLINKPROGRAMPROC,glLinkProgram); G(PFNGLUSEPROGRAMPROC,glUseProgram); G(PFNGLGETUNIFORMLOCATIONPROC,glGetUniformLocation); G(PFNGLUNIFORM4FPROC,glUniform4f);
 t=now(); GLuint b; glGenBuffers(1,&b); glBindBuffer(GL_ARRAY_BUFFER,b); int N=300000; float*v=malloc(N*12); for(int i=0;i<N*3;i++) v[i]=((i*7919u)%2000)/1000.f-1; glBufferData(GL_ARRAY_BUFFER,N*12,v,GL_STATIC_DRAW); const char*vs="uniform vec4 o; void main(){ gl_Position=vec4(gl_Vertex.xyz*0.02+o.xyz,1.0); }",*fs="void main(){ gl_FragColor=vec4(0.2,0.6,1.0,1.0); }"; GLuint p=glCreateProgram(),a=glCreateShader(GL_VERTEX_SHADER),c=glCreateShader(GL_FRAGMENT_SHADER); glShaderSource(a,1,&vs,0); glShaderSource(c,1,&fs,0); glCompileShader(a); glCompileShader(c); glAttachShader(p,a); glAttachShader(p,c); glLinkProgram(p); glUseProgram(p); GLint o=glGetUniformLocation(p,"o"); if (o<0) return 1; glEnableClientState(GL_VERTEX_ARRAY); glVertexPointer(3,GL_FLOAT,0,0); glUniform4f(o,0,0,0,0); glDrawArrays(GL_TRIANGLES,0,3); glFinish(); printf("编着色器 %.1f\n",now()-t);
 t=now(); for(int n=0;n<100;n++){ glClear(GL_COLOR_BUFFER_BIT); for(int i=0;i<3000;i++){ glUniform4f(o,(i%50)/25.f-1,(i/50)/30.f-1,0,0); glDrawArrays(GL_TRIANGLES,(i*30)%200000,30); } glFinish(); } printf("画 30万次 %.0f\n",now()-t);
 t=now(); for(int n=0;n<100;n++){ glClear(GL_COLOR_BUFFER_BIT); glDrawArrays(GL_TRIANGLES,0,N); glFinish(); } printf("一次 10万个三角形，100 次 %.0f\n",now()-t);
 glUseProgram(0); glBindBuffer(GL_ARRAY_BUFFER,0); glDisableClientState(GL_VERTEX_ARRAY);
 GLuint x; glGenTextures(1,&x); glBindTexture(GL_TEXTURE_2D,x); glTexParameteri(GL_TEXTURE_2D,GL_TEXTURE_MIN_FILTER,GL_LINEAR); char*px=calloc(4,1024*1024); glEnable(GL_TEXTURE_2D);
 t=now(); for(int n=0;n<200;n++){ px[n]=n; if(!n) glTexImage2D(GL_TEXTURE_2D,0,GL_RGBA,1024,1024,0,GL_RGBA,GL_UNSIGNED_BYTE,px); else glTexSubImage2D(GL_TEXTURE_2D,0,0,0,1024,1024,GL_RGBA,GL_UNSIGNED_BYTE,px); glBegin(GL_QUADS); glTexCoord2f(0,0); glVertex2f(-1,-1); glTexCoord2f(1,0); glVertex2f(1,-1); glTexCoord2f(1,1); glVertex2f(1,1); glTexCoord2f(0,1); glVertex2f(-1,1); glEnd(); glFlush(); } glFinish(); printf("传 1024 贴图 200 次 %.0f\n",now()-t); glDisable(GL_TEXTURE_2D);
 t=now(); for(int n=0;n<100;n++){ glReadPixels(0,0,640,480,GL_BGRA,GL_UNSIGNED_BYTE,px);} printf("读回 100 次 %.0f\n",now()-t);
 if (glGetError()) return 1;
 } return 0; }
