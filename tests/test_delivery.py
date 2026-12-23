"""The approved asset is fetched from the website. Fallback cannot merge bytes."""
from pathlib import Path
import hashlib
import io
import ssl
import sys
import unittest
import urllib.error
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from astral import channel as c, core


class DeliveryTests(unittest.TestCase):
    def setUp(self):
        self.data = b"approved"
        self.version = "1.2.3"
        self.meta = {"version":self.version, "size":len(self.data),
                     "sha256":hashlib.sha256(self.data).hexdigest()}
        self.site = c.site_url(self.version)
        self.github = c.url(self.version)
        self.assertEqual(self.site, "https://astral-launcher-win.pages.dev/ASTRAL-Linux-1.2.3-x86_64.tar.gz")

    def test_uses_only_the_versioned_site_path(self):
        for invalid in ("v1.2.1", "../1.2.3", "1.2.3?", "1.2.3/other", "1.02.3", "1.2"):
            with self.assertRaises(core.Problem):
                c.site_url(invalid)
        with self.assertRaises(core.Problem):
            c.Redirects().redirect_request(c.urllib.request.Request(self.site),None,302,"",{},self.github)

    def test_github_backup_only_on_transport_outage_before_any_bytes(self):
        for code in (404,408,429,500,502,503,504,599):
            calls=[]
            def failover(url,limit,out,report):
                calls.append(url)
                self.assertEqual(limit,len(self.data))
                if url == self.site:
                    raise urllib.error.HTTPError(url,code,"unavailable",{},None)
                return out.write(self.data)
            out=io.BytesIO()
            self.assertEqual(c.download_release(self.meta,out,None,failover),len(self.data))
            self.assertEqual(calls,[self.site,self.github])
            self.assertEqual(out.getvalue(),self.data)

    def test_wrong_response_and_certificates_do_not_fall_back(self):
        failures = [urllib.error.HTTPError(self.site,n,"",{},None) for n in (301,401,403,409,416)]
        failures.extend([core.Problem("bad hash"), urllib.error.URLError(ssl.SSLError("Certificate error"))])
        for error in failures:
            calls=[]
            def get(url,*args):
                calls.append(url)
                raise error
            with self.assertRaises(type(error)):
                c.download_release(self.meta,io.BytesIO(),None,get)
            self.assertEqual(calls,[self.site])

    def test_partial_transfer_never_appends_a_second_download(self):
        calls=[]
        def broken(url,limit,out,report):
            calls.append(url)
            out.write(self.data[:2])
            raise TimeoutError("Disconnected")
        partial=io.BytesIO()
        with self.assertRaises(core.Problem):
            c.download_release(self.meta,partial,None,broken)
        self.assertEqual(calls,[self.site])
        self.assertEqual(partial.getvalue(),self.data[:2])

    def test_require_matching_r2_headers_and_bytes(self):
        def transfer(status=200,**changes):
            headers={"Content-Length":str(len(self.data)), "X-Astral-Source":"r2",
                     "X-Astral-SHA256":self.meta["sha256"]} | changes
            reply=io.BytesIO(self.data)
            reply.status=status
            reply.geturl=lambda:self.site
            reply.getheader=headers.get
            with patch.object(c.urllib.request,"build_opener") as opener:
                opener.return_value.open.return_value=reply
                return c.fetch(self.site,len(self.data),io.BytesIO())
        self.assertEqual(transfer(),len(self.data))
        for key,bad in (("Content-Length","1"), ("X-Astral-Source","other"),
                        ("X-Astral-SHA256",""), ("X-Astral-SHA256","c"*64)):
            with self.assertRaises(core.Problem):
                transfer(**{key:bad})
        with self.assertRaises(core.Problem):
            transfer(status=206)


if __name__=="__main__":
    unittest.main()
