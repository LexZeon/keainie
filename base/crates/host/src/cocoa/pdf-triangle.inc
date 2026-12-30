// SPDX-License-Identifier: LGPL-2.1-or-later
// 微软 [MS-EMF] EMR_GRADIENTFILL、TriVertex、GradientTriangle。位置是逻辑坐标，
// 按 Window/dc_world、dc_map_4 与 base_nt::xform 一样先取到 1/16，再取整。
struct mesh_point {
    int64_t x,y;
    unsigned rgb[3];
};
static struct mesh_point mesh_point(struct quartz *q,Bytes p){
    CGPoint d=q->CGPointApplyAffineTransform(point(p),q->map);
    return (struct mesh_point){device_coordinate(d.x),device_coordinate(d.y),{word(p+8),word(p+10),word(p+12)}};
}

// Window/be_gradient_tri、rgn_polygon_triangle：整数行，含上、左，不含下、右。
// 交点向上取整。两个 32 位有符号坐标相差可达 2^32-1，乘积和颜色分子要用宽整数。
static int64_t mesh_cross(struct mesh_point a,struct mesh_point b,int64_t y){
    if(a.y>b.y){struct mesh_point t=a;a=b;b=t;}
    int64_t dy=b.y-a.y;
    __int128 n=(__int128)(y-a.y)*(b.x-a.x);
    return a.x+n/dy+(n%dy>0);
}
static __int128 mesh_area(struct mesh_point a,struct mesh_point b,int64_t x,int64_t y){
    return (__int128)(b.x-a.x)*(y-a.y)-(__int128)(b.y-a.y)*(x-a.x);
}

// Window/be_gradient_tri、dibdraw_triangle_*：裁掉纸外的行和列，权重仍按原来三点算。
// 每横移一格，三个面积的增量固定。先按 16 位插值，末尾才取高字节。
// 微软 GradientFill 不做透明混合。纸面保留 RGB，只有三角形以外的空白才透明。
static bool mesh_paint(struct quartz *q,struct dib *d,CGRect box,struct mesh_point v[3],bool color){
    __int128 area=mesh_area(v[0],v[1],v[2].x,v[2].y);
    if(!area)return true;
    int64_t x0=box.origin.x,y0=box.origin.y,x1=x0+(int64_t)d->w,y1=y0+(int64_t)d->h;
    int64_t top=MAX(y0,MIN(v[0].y,MIN(v[1].y,v[2].y)));
    int64_t bottom=MIN(y1,MAX(v[0].y,MAX(v[1].y,v[2].y)));
    unsigned char *pixels=d->data.mutableBytes;
    for(int64_t y=top;y<bottom;y++){
        int64_t left=x1,right=x0;
        for(int k=0;k<3;k++){
            struct mesh_point a=v[k],b=v[(k+1)%3];
            if((a.y<=y)==(b.y<=y))continue;
            int64_t x=mesh_cross(a,b,y);
            left=MIN(left,x);right=MAX(right,x);
        }
        left=MAX(left,x0);right=MIN(right,x1);
        // 本页限制扫描的行数和实际着色点数，叠画同一小块也计数。
        if((q->mesh_work+=1+MAX(0,right-left))>128000000)return false;
        if(left>=right)continue;
        __int128 sum[3]={0},step[3]={0};
        for(int k=0;k<3;k++){
            struct mesh_point a=v[(k+1)%3],b=v[(k+2)%3];
            __int128 part=mesh_area(a,b,left,y);
            for(int j=0;j<3;j++){
                sum[j]+=part*v[k].rgb[j];
                step[j]+=(a.y-b.y)*v[k].rgb[j];
            }
        }
        unsigned char *dst=pixels+4*((y-y0)*d->w+(left-x0));
        for(int64_t x=left;x<right;x++,dst+=4){
            for(int j=0;j<3;j++){
                dst[j]=(sum[j]/area)>>8;
                sum[j]+=step[j];
            }
            if(!color)dst[0]=dst[1]=dst[2]=(299*dst[0]+587*dst[1]+114*dst[2]+500)/1000;
            dst[3]=255;
        }
    }
    return true;
}

// Apple Quartz 2D 的预乘 RGBA。每块先清成透明，片与片共用像素，
// 整块只贴一次，保留裁剪孔和片间底色。块边不改变插值的原点。
static bool mesh_tile(struct quartz *q,CGContextRef c,Bytes data,Bytes picks,size_t shapes,CGRect box,bool color){
    size_t w=box.size.width,h=box.size.height;
    if((q->mesh_work+=shapes)>128000000)return false;
    struct dib d={.w=w,.h=h,.data=buffer(4*w*h)};
    if(!d.data)return false;
    for(size_t j=0;j<shapes;j++,picks+=12){
        struct mesh_point v[3];
        for(int k=0;k<3;k++)v[k]=mesh_point(q,data+16ull*u(picks+4*k));
        if(!mesh_paint(q,&d,box,v,color))return false;
    }
    CGImageRef img=image(q,&d);
    if(!img)return false;
    place(q,c,box,img,false);
    q->CGImageRelease(img);
    return true;
}

// [MS-EMF] 顶点表后是每片三个无符号索引，不能信任记录自报的包围框。
// 先查完整张表，再按设备坐标裁纸。600 DPI 整张 Letter 已超过单图限制，
// 每次只画至多 2048×2048，仍和局部回贴共用每页 6400 万点的额度。
static bool mesh_gradient(struct quartz *q,CGContextRef c,Bytes data,size_t vertices,size_t shapes,bool color){
    if(!vertices || !shapes || shapes>1000000)return false;
    Bytes picks=data+16*vertices;
    int64_t left=INT32_MAX,top=INT32_MAX,right=INT32_MIN,bottom=INT32_MIN;
    for(size_t j=0;j<3*shapes;j++){
        size_t index=u(picks+4*j);
        if(index>=vertices)return false;
        struct mesh_point v=mesh_point(q,data+16*index);
        left=MIN(left,v.x);right=MAX(right,v.x);
        top=MIN(top,v.y);bottom=MAX(bottom,v.y);
    }
    CGRect box=tile_box(q,c,CGRectMake(left,top,right-left,bottom-top));
    if(q->CGRectIsEmpty(box))return true;
    if(!isfinite(box.size.width+box.size.height) || box.size.width>65536 || box.size.height>65536)return false;
    size_t w=box.size.width,h=box.size.height;
    if((q->pixels+=w*h)>64000000)return false;
    q->CGContextConcatCTM(c,q->CGAffineTransformInvert(q->map));
    for(size_t y=0;y<h;y+=2048)for(size_t x=0;x<w;x+=2048)@autoreleasepool {
        CGRect tile=CGRectMake(box.origin.x+x,box.origin.y+y,MIN(2048,w-x),MIN(2048,h-y));
        if(!mesh_tile(q,c,data,picks,shapes,tile,color))return false;
    }
    return true;
}
