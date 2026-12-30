// SPDX-License-Identifier: LGPL-2.1-or-later
// 只编进题目。固定答话仍走真正的消息队列、事件和撤销。
static int notice(Obj *o,unsigned op,unsigned tag,unsigned value,LPCWSTR a,LPCWSTR b,LPCWSTR c)
{
    int n;
    Packet *p=packet(op,tag,value,a,b,c,NULL,&n);
    return p && SUCCEEDED(later(o,NULL,NULL,S_OK,NULL,p));
}
static int fixture(Obj *w,Packet *p)
{
    unsigned t=p->tag;
    switch (p->op) {
    case WatchMenu:
        if (!p->value) return 1;
        return notice(w,MenuOpening,110,2,L"about:blank",L"https://127.0.0.1/\nlink",L"picture");
    case CancelDownload: return t==104 || t==113 || t==123 || t==124;
    case Focus: {
        int size;
        Packet *zoom=packet(UserZoom,0,0,NULL,NULL,NULL,NULL,&size);
        if (!zoom) return 0;
        zoom->zoom=1.75;
        if (FAILED(later(w,NULL,NULL,S_OK,NULL,zoom))) return 0;
        notice(w,UserZoom,0,1,NULL,NULL,NULL);
        notice(w,FocusIn,0,0,NULL,NULL,NULL);
        notice(w,TabOut,0,1,NULL,NULL,NULL);
        notice(w,Fullscreen,0,1,NULL,NULL,NULL);
        notice(w,Fullscreen,0,0,NULL,NULL,NULL);
        notice(w,Accelerator,101,65,NULL,NULL,NULL);
        notice(w,NewWindow,102,1,L"https://127.0.0.1/popup",NULL,NULL);
        notice(w,AskPermission,103,2,L"about:blank",NULL,NULL);
        notice(w,Downloading,104,0,L"https://127.0.0.1/save",L"save",NULL);
        notice(w,RendererGone,0,1,NULL,NULL,NULL);
        return notice(w,Closing,105,0,NULL,NULL,NULL);
    }
    case LeaveFocus: return notice(w,FocusOut,0,0,NULL,NULL,NULL);
    case SaveDownload: case PrintPdf: case Preview: {
        if (p->op==SaveDownload && t==126) return notice(w,DownloadEnd,t,1,NULL,NULL,NULL);
        // 只核对 IStream 传输和 32 位回调退栈，替身不给图片。
        Packet *chunk=calloc(1,sizeof(Packet)+4);
        if (!chunk) return 0;
        chunk->op=p->op==Preview?PreviewData:p->op==SaveDownload?DownloadData:PdfData; chunk->tag=t; chunk->value=4;
        memcpy(chunk->text,p->op==PrintPdf?"%PDF":"test",4);
        if (FAILED(later(w,NULL,NULL,S_OK,NULL,chunk))) return 0;
        if (!notice(w,p->op==Preview?PreviewEnd:p->op==SaveDownload?DownloadEnd:PdfEnd,t,1,NULL,NULL,NULL)) return 0;
        // 下载依次测新建、碰到已有文件、写完一块再取消、临时名被换。前一份收尾后才开始下一份。
        if (p->op==SaveDownload && t>=111 && t<114)
            return notice(w,Downloading,t+1,0,L"https://127.0.0.1/save",L"save",NULL);
        return 1;
    }
    case AnswerKey: return t==101 && !p->value;
    case SendRequest: {
        LPCWSTR method=next(p->text),headers=next(method),body=next(headers);
        if (wcscmp(method,L"POST") || wcscmp(body,L"610062")) return 0;
        free(w->text[3]); w->text[3]=_wcsdup(p->text);
        int n;
        Packet *start=packet(Starting,++w->tag,1,p->text,method,headers,body,&n);
        return start && SUCCEEDED(later(w,NULL,NULL,S_OK,NULL,start));
    }
    case SupplyResponse: {
        LPCWSTR raw=next(next(p->text));
        if (p->value!=201 || wcscmp(p->text,L"Created") || !wcsstr(raw,L"X-Result: yes") ||
            p->left!=3 || memcmp(next(next(raw)),"a\0b",3)) return 0;
        int n;
        Packet *reply=packet(ResponseReceived,t,201,w->text[3],L"POST\nCreated",raw,L"610062",&n);
        if (!reply || FAILED(later(w,NULL,NULL,S_OK,NULL,reply))) return 0;
        notice(w,Downloading,111,0,L"https://127.0.0.1/save",L"save",NULL);
        // ADR 0366：交付前临时名换了文件、写到一半取消、已有同名文件、空下载。
        notice(w,Downloading,122,0,L"about:blank",L"switched",NULL);
        notice(w,Downloading,123,0,L"about:blank",L"cancelled",NULL);
        notice(w,Downloading,124,0,L"about:blank",L"stop",NULL);
        notice(w,Downloading,125,0,L"about:blank",L"occupied",NULL);
        notice(w,Downloading,126,0,L"about:blank",L"empty",NULL);
        notice(w,Committed,t,0,w->text[3],NULL,NULL);
        notice(w,Ready,t,0,NULL,NULL,NULL);
        return notice(w,Finished,t,0,NULL,NULL,NULL);
    }
    case Url: case Html: case Refresh: case Back: case Forward:
        free(w->text[3]);
        w->text[3]=_wcsdup(p->op==Url?p->text:L"about:blank");
        return notice(w,Starting,++w->tag,1,w->text[3],NULL,NULL);
    case Decide:
        if (t==103 || t==110) return !p->value;
        if (!p->value) return notice(w,Finished,t,14,NULL,NULL,NULL);
        if (!wcscmp(w->text[3],L"https://127.0.0.1/bad")) {
            notice(w,Finished,t,5,NULL,NULL,NULL);
            return notice(w,BadCertificate,t,5,w->text[3],NULL,NULL);
        }

        notice(w,Committed,t,0,w->text[3],NULL,NULL);
        if (w->hosts) {
            int size;
            Packet *call=packet(HostCall,t,2,L"calc",L"run",L"shi",L"n7",&size);
            if (!call || FAILED(later(w,NULL,NULL,S_OK,NULL,call))) return 0;
        }
        // WKWebView.title 的观察通知和完成时读回可以重合，换页途中也可以为空。
        if (t>2) notice(w,Titled,t,0,L"",NULL,NULL);
        for (int i=0;i<2;i++) notice(w,Titled,t,0,!wcsncmp(w->text[3],L"file:",5)?L"disk":L"local",NULL,NULL);
        notice(w,Ready,t,0,NULL,NULL,NULL);
        return notice(w,Finished,t,0,NULL,NULL,NULL);
    case ReplyHost:
        if (p->value!=1 || wcscmp(p->text,L"host-ok")) return 0;
        return notice(w,Received,t,1,w->text[0],L"\"host-ok\"",p->text);
    case Evaluate:
        if (p->flags&64) return 0;
        return notice(w,ShowDialog,t,2,L"about:blank",L"question",L"default");
    case ReplyDialog:
        if (!p->value || wcscmp(p->text,L"accepted")) return 0;
        notice(w,Titled,0,0,L"updated",NULL,NULL);
        return notice(w,Evaluated,t,0,L"42",NULL,NULL);
    case Plain: return notice(w,Received,t,1,w->text[0],L"\"ping\"",L"ping");
    case Json: return notice(w,Received,t,0,w->text[0],L"{\"ok\":1}",NULL);
    // 探针只建一个会话 Cookie。检查写入与选择删除的参数，空列表也走完成回调。
    case SetCookie:
        if (p->value!=4 || p->expires!=-1 || wcscmp(p->text,L"key")) return 0;
        w->visible=TRUE; return 1;
    case DeletePair:
        if (wcscmp(next(p->text),L"key")) return 0;
        if (!wcscmp(next(next(next(p->text))),L"/")) w->visible=FALSE;
        return 1;
    case DeleteUri:
        if (wcscmp(next(p->text),L"key") || wcscmp(p->text,L"https://127.0.0.1/")) return 0;
        w->visible=FALSE; return 1;
    case GetJar:
        if (w->visible) {
            int size;
            Packet *item=packet(CookieItem,t,4,L"key",L"value",L"127.0.0.1",L"/",&size);
            if (!item) return 0;
            item->expires=-1;
            if (FAILED(later(w,NULL,NULL,S_OK,NULL,item))) return 0;
        }
        return notice(w,JarEnd,t,0,NULL,NULL,NULL);
    default: return 1;
    }
}
