/* Test-only Linux/glibc interposer. Launch only the private scalar probe with LD_PRELOAD. */
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <fcntl.h>
#include <sys/mman.h>
#include <unistd.h>
extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t,size_t);
extern void *__libc_realloc(void *,size_t);
static _Atomic uint64_t *totals;
__attribute__((constructor)) static void setup(void) {
    int fd=open(getenv("ALLOC_TAP"),O_RDWR|O_CLOEXEC);
    if(fd<0) _exit(70);
    void *p=mmap(NULL,3*sizeof(uint64_t),PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);
    if(p==MAP_FAILED) _exit(71);
    totals=p;
    close(fd);
}
static void count(int index) {
    if(totals) atomic_fetch_add_explicit(&totals[index],1,memory_order_relaxed);
}
void *malloc(size_t size) { count(0); return __libc_malloc(size); }
void *calloc(size_t n,size_t size) { count(1); return __libc_calloc(n,size); }
void *realloc(void *ptr,size_t size) { count(2); return __libc_realloc(ptr,size); }
